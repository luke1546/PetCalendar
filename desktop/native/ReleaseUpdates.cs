using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

namespace PetCalendarDesktop {
    internal enum UpdateStage { Downloading, Verifying, Installing }

    internal sealed class UpdateProgress {
        internal readonly UpdateStage Stage;
        internal readonly int? Percent;
        internal UpdateProgress(UpdateStage stage,int? percent=null){Stage=stage;Percent=percent;}
    }

    internal static class ReleaseUpdates {
        const string ReleasePage="https://github.com/luke1546/PetCalendar/releases/latest";
        static readonly HttpClient ReleaseClient=new HttpClient(new HttpClientHandler{AllowAutoRedirect=false}){Timeout=TimeSpan.FromSeconds(10)};
        static Task<Version> lookup;

        internal static Task<Version> Check(){
            if(lookup==null||lookup.IsCompleted)lookup=TryGetLatestVersion();
            return lookup;
        }
        static async Task<Version> TryGetLatestVersion(){
            try{return await FetchLatestVersion();}
            catch(HttpRequestException){return null;}
            catch(TaskCanceledException){return null;}
            catch(InvalidDataException){return null;}
        }
        internal static Version ReadReleaseVersion(Uri location){
            const string tagPath="/luke1546/PetCalendar/releases/tag/v";
            Uri target;Version version;
            if(location==null||!Uri.TryCreate(new Uri(ReleasePage),location,out target)||
                target.Scheme!=Uri.UriSchemeHttps||target.Host!="github.com"||!target.IsDefaultPort||
                !target.AbsolutePath.StartsWith(tagPath,StringComparison.OrdinalIgnoreCase)||
                !Version.TryParse(target.AbsolutePath.Substring(tagPath.Length),out version)||version.Build<0||version.Revision>=0)
                throw new InvalidDataException("릴리스 버전을 읽지 못했습니다.");
            return version;
        }
        static async Task<Version> FetchLatestVersion(){
            using(var request=new HttpRequestMessage(HttpMethod.Get,ReleasePage)){
                request.Headers.UserAgent.ParseAdd("PetCalendar/"+DesktopHost.AppVersion);
                using(var response=await ReleaseClient.SendAsync(request,HttpCompletionOption.ResponseHeadersRead)){
                    var status=(int)response.StatusCode;
                    if(status<300||status>=400)throw new HttpRequestException("릴리스 페이지가 버전 주소를 반환하지 않았습니다.");
                    return ReadReleaseVersion(response.Headers.Location);
                }
            }
        }
        const string InstallKey=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\PetCalendarDesktop";
        const string DownloadRoot="https://github.com/luke1546/PetCalendar/releases/download/v";
        static readonly HttpClient DownloadClient=new HttpClient(new HttpClientHandler{AllowAutoRedirect=false});

        internal static bool IsInstalled(string root,string dataDir){
            try{
                using(var key=Registry.CurrentUser.OpenSubKey(InstallKey)){
                    return key!=null&&SameFolder(key.GetValue("InstallLocation") as string,root)&&SameFolder(key.GetValue("DataDir") as string,dataDir);
                }
            }catch(IOException){return false;}
            catch(UnauthorizedAccessException){return false;}
            catch(System.Security.SecurityException){return false;}
            catch(ArgumentException){return false;}
            catch(NotSupportedException){return false;}
        }
        static bool SameFolder(string registered,string actual){
            return !String.IsNullOrEmpty(registered)&&String.Equals(Path.GetFullPath(registered).TrimEnd('\\'),Path.GetFullPath(actual).TrimEnd('\\'),StringComparison.OrdinalIgnoreCase);
        }
        internal static async Task StartInstaller(Version version,IProgress<UpdateProgress> progress){
            if(version<=DesktopHost.AppVersion||version.Revision>=0||version.Build<0)throw new InvalidDataException("업데이트 버전을 확인하지 못했습니다.");
            string folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"PetCalendar","updates");
            Directory.CreateDirectory(folder);
            foreach(var old in Directory.EnumerateFiles(folder,"PetCalendar-Setup-*.exe")){
                try{if(File.GetLastWriteTimeUtc(old)<DateTime.UtcNow.AddDays(-1))File.Delete(old);}
                catch(IOException){}
                catch(UnauthorizedAccessException){}
            }

            string asset="PetCalendar-Setup-"+version+".exe";
            var release=new Uri(DownloadRoot+version+"/");
            string installer=Path.Combine(folder,"PetCalendar-Setup-"+version+"-"+Guid.NewGuid().ToString("N")+".exe");
            try{
                using(var timeout=new CancellationTokenSource(TimeSpan.FromMinutes(3)))
                using(var manifest=new MemoryStream()){
                    await DownloadAsset(new Uri(release,"SHA256SUMS.txt"),manifest,16*1024,timeout.Token).ConfigureAwait(false);
                    string expected=ReadInstallerHash(Encoding.ASCII.GetString(manifest.ToArray()),asset);
                    using(var file=new FileStream(installer,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.Read,81920,true)){
                        await DownloadAsset(new Uri(release,asset),file,256L*1024*1024,timeout.Token,
                            percent=>progress.Report(new UpdateProgress(UpdateStage.Downloading,percent))).ConfigureAwait(false);
                        progress.Report(new UpdateProgress(UpdateStage.Verifying));
                        await file.FlushAsync(timeout.Token).ConfigureAwait(false);
                        file.Position=0;VerifyInstallerHash(file,expected);
                    }
                }
                if(FileVersionInfo.GetVersionInfo(installer).FileVersion!=version+".0")throw new InvalidDataException("설치 파일의 버전이 일치하지 않습니다.");
                progress.Report(new UpdateProgress(UpdateStage.Installing));
                using(var process=Process.Start(new ProcessStartInfo(installer,"/S /UPDATE=1"){UseShellExecute=false,WorkingDirectory=folder})){
                    if(process==null)throw new IOException("업데이트 설치 파일을 실행하지 못했습니다.");
                    await Task.Run(()=>process.WaitForExit()).ConfigureAwait(false);
                    if(process.ExitCode!=0)throw new IOException("펫 캘린더 설치에 실패했습니다.");
                }
            }catch{
                try{File.Delete(installer);}catch(IOException){}catch(UnauthorizedAccessException){}
                throw;
            }
        }
        internal static string ReadInstallerHash(string manifest,string asset){
            var matches=manifest.Split('\n').Select(line=>line.Split((char[])null,StringSplitOptions.RemoveEmptyEntries))
                .Where(parts=>parts.Length==2&&parts[1]==asset).ToArray();
            if(matches.Length!=1||matches[0][0].Length!=64||!matches[0][0].All(Uri.IsHexDigit))
                throw new InvalidDataException("설치 파일의 체크섬을 확인하지 못했습니다.");
            return matches[0][0];
        }
        internal static void VerifyInstallerHash(Stream file,string expected){
            using(var sha=SHA256.Create()){
                var actual=BitConverter.ToString(sha.ComputeHash(file)).Replace("-","");
                if(!String.Equals(expected,actual,StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("설치 파일의 체크섬이 일치하지 않습니다.");
            }
        }
        static async Task DownloadAsset(Uri address,Stream target,long limit,CancellationToken token,Action<int?> report=null){
            for(int redirects=0;redirects<5;redirects++){
                if(address.Scheme!=Uri.UriSchemeHttps||!address.IsDefaultPort||
                    (address.Host!="github.com"&&address.Host!="release-assets.githubusercontent.com"))
                    throw new InvalidDataException("릴리스 다운로드 주소를 확인하지 못했습니다.");
                using(var response=await DownloadClient.GetAsync(address,HttpCompletionOption.ResponseHeadersRead,token).ConfigureAwait(false)){
                    int status=(int)response.StatusCode;
                    if(status>=300&&status<400&&response.Headers.Location!=null){
                        address=new Uri(address,response.Headers.Location);
                        continue;
                    }
                    response.EnsureSuccessStatusCode();
                    if(response.Content.Headers.ContentLength>limit)throw new InvalidDataException("릴리스 파일 크기가 너무 큽니다.");
                    using(var input=await response.Content.ReadAsStreamAsync().ConfigureAwait(false)){
                        await CopyAsset(input,target,limit,response.Content.Headers.ContentLength,token,report).ConfigureAwait(false);
                    }
                    return;
                }
            }
            throw new InvalidDataException("릴리스 다운로드 주소가 너무 많이 변경되었습니다.");
        }
        internal static async Task CopyAsset(Stream input,Stream target,long limit,long? length,CancellationToken token,Action<int?> report){
            int? last=length>0?(int?)0:null;
            if(report!=null)report(last);
            var buffer=new byte[81920];int count;
            long bytes=0;
            while((count=await input.ReadAsync(buffer,0,buffer.Length,token).ConfigureAwait(false))!=0){
                bytes+=count;
                if(bytes>limit)throw new InvalidDataException("릴리스 파일 크기가 너무 큽니다.");
                await target.WriteAsync(buffer,0,count,token).ConfigureAwait(false);
                if(report!=null&&length>0){
                    int percent=(int)Math.Min(100,bytes*100/length.Value);
                    if(percent!=last){last=percent;report(percent);}
                }
            }
        }
        internal static bool OpenDownloadPage(IWin32Window owner){
            try{Process.Start(new ProcessStartInfo(ReleasePage){UseShellExecute=true});return true;}
            catch(System.ComponentModel.Win32Exception){
                MessageBox.Show(owner,"브라우저를 열지 못했어요. 다운로드 주소는 아래와 같아요.\n"+ReleasePage,"업데이트 확인",MessageBoxButtons.OK,MessageBoxIcon.Warning);
                return false;
            }
        }
    }
}
