using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace PetCalendarDesktop {
    // <output class="hotkey-preview">
    public sealed class HotkeyPreview : Control {
        public HotkeyPreview(){SetStyle(ControlStyles.UserPaint|ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw,true);}
        float Sc{get{return DeviceDpi/96f;}}
        Font TextFont{get{return Ui.Font(Sc,13,700,"consolas");}}
        public Size Preferred(){float s=Sc;return new Size((int)Math.Ceiling(Ui.Width(Text,TextFont)+26*s+2*s),(int)Math.Ceiling(Math.Max(36*s,TextFont.GetHeight()+16*s+2*s)));}
        protected override void OnTextChanged(EventArgs e){base.OnTextChanged(e);Invalidate();var p=Parent as FlowPanel;if(p!=null)p.Reflow();}
        protected override void OnPaint(PaintEventArgs e){var g=e.Graphics;float s=Sc;g.Clear(Ui.C("#fffaf1"));Ui.Prepare(g);Ui.Box(g,new RectangleF(0,0,Width,Height),7*s,Ui.C("#fff0cf"),Ui.C("#ceba96"),s);Ui.Text(g,Text,TextFont,ClientRectangle,DesktopTheme.Ink,TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);}
    }
    public sealed class SettingsDialog : DialogForm {
        readonly Btn checkUpdates=Css.Button("업데이트 확인");
        readonly TextItem updateStatus=new TextItem("",11,400,Ui.C("#79694f"));
        readonly ProgressBar updateProgress=new ProgressBar{MarqueeAnimationSpeed=35,AccessibleName="업데이트 진행률"};
        readonly ControlItem updateProgressItem;
        bool checkingUpdates;
        readonly DesktopHost host;readonly GroupItem petGroup,keyGroup,notifyGroup,dataGroup,screenGroup;
        readonly ThemeCheckBox petsEnabled=Css.Check("데스크톱 펫 사용"),summaryEnabled=Css.Check("오늘 일정 정기 안내",12,true),chatterEnabled=Css.Check("일상 대화 사용",12,true);
        readonly SelectField species=Css.Select("cat","고양이","dog","포메라니안","redPanda","레서판다","capybara","카피바라","squirrel","다람쥐","alpaca","알파카","elephant","코끼리","random","랜덤");
        readonly Btn addPet=Css.Button("한 마리 추가",BtnKind.Primary),savePetSpeech=Css.Button("주기 적용"),previewPetSpeech=Css.Button("지금 안내 듣기");
        readonly ThemeCheckBox bedEnabled=Css.Check("펫 침대 놓기",12,true),toyEnabled=Css.Check("마우스 장난감 놀이",12,true);readonly Btn openDiary=Css.Button("펫 일기 보기",BtnKind.Normal,11);readonly TimeField diaryTime=new TimeField();
        readonly TextItem affinityList=new TextItem("",12,400,Ui.C("#6e5d45"),1.9f){Top=10,Bottom=4};readonly TextItem snackStatus=Css.Hint("");
        readonly InputBox userTitle=new InputBox(false){MaxLength=8,Placeholder="예: 집사, 언니, 주인님"};readonly Btn saveTitle=Css.Button("호칭 적용");
        readonly NumberBox minutes=new NumberBox{MinValue=1,MaxValue=1440};readonly TextItem petsStatus=Css.Hint("데스크톱 펫이 꺼져 있습니다.");
        readonly ThemeCheckBox hotkeyEnabled=Css.Check("단축키 사용",12,true),ctrl=Css.Check("Ctrl",12,true),alt=Css.Check("Alt"),shift=Css.Check("Shift");
        readonly SelectField hotkeyKey=new SelectField();readonly HotkeyPreview preview=new HotkeyPreview{Text="Alt + `"};readonly Btn resetHotkey=Css.Button("기본값"),saveHotkey=Css.Button("단축키 적용",BtnKind.Primary);readonly TextItem hotkeyStatus=new TextItem("",11,400,Ui.C("#79694f"),1.8f);
        readonly Btn toggleWidget=Css.Button("위젯 열기");readonly ThemeCheckBox widgetTopmost=Css.Check("항상 위에 표시"),widgetLocked=Css.Check("위젯 위치·크기 고정");
        readonly TextItem notificationDescription=Css.P(""),permissionStatus=Css.Hint("");readonly Btn enableNotifications=Css.Button("데스크톱 알림 켜기"),testNotification=Css.Button("알림 테스트");
        readonly ThemeCheckBox notificationSound=Css.Check("알림 소리");readonly SelectField defaultReminder=Css.Reminders();
        readonly Btn exportBackup=Css.Button("백업 내보내기",BtnKind.Normal,11,"download"),importBackup=Css.Button("백업 복원",BtnKind.Normal,11,"upload"),importIcs=Css.Button("일정 파일 가져오기 (.ics)",BtnKind.Normal,11,"upload"),exportIcs=Css.Button("일정 파일로 내보내기",BtnKind.Normal,11,"download"),chooseBackupFolder=Css.Button("폴더 고르기",BtnKind.Normal,11),backupNow=Css.Button("지금 백업");
        readonly SelectField backupInterval=Css.Select("off","끄기","daily","매일","weekly","매주");readonly TextItem backupStatus=Css.Hint("");
        readonly SelectField textScale=Css.Select("0","작게","1","보통","2","크게");readonly ThemeCheckBox boldText=Css.Check("글씨 굵게",12);readonly SelectField fontFamily=FontSelect();
        static SelectField FontSelect(){var f=new SelectField();foreach(var o in AppFonts.Options)f.Add(o.Key,o.Value);return f;}
        Dictionary<string,object> petsPreference,widgetPreference;bool petsSaving,petsRefreshPending,petSpeechDirty,widgetSaving,syncing;
        static readonly int[] Keys={9,32,192,65,66,67,68,69,70,71,72,73,74,75,76,77,78,79,80,81,82,83,84,85,86,87,88,89,90,48,49,50,51,52,53,54,55,56,57,112,113,114,115,116,117,118,119,120,121,122};
        public SettingsDialog(CalendarView view,DesktopHost owner):base(view,"설정 및 백업"){
            host=owner;
            foreach(var b in new[]{addPet,savePetSpeech,previewPetSpeech}){b.MinH=40;}
            foreach(int k in Keys)hotkeyKey.Add(k.ToString(),k==9?"Tab":k==32?"Space":k==192?"` (백틱 · ~)":k>=112?"F"+(k-111):((char)k).ToString());
            updateProgressItem=new ControlItem(updateProgress){Top=4,FixedHeight=8,Visible=false};
            var versionStatus=new BoxItem().Add(updateStatus,updateProgressItem);
            var versionRow=new RowItem(12,versionStatus,new ControlItem(checkUpdates,false)){Columns=new[]{-1f,0f},AlignEnd=true,Bottom=8};
            Body.Add(versionRow);
            checkUpdates.Click+=CheckUpdates;
            RenderUpdateProgress();
            // 데스크톱 펫
            petGroup=new GroupItem("데스크톱 펫",true);var pets=Section();
            pets.Add(Css.H3("데스크톱 펫"),Css.P("작은 친구가 바탕화면과 창 위를 산책해요."),new CssCheck(petsEnabled,12));
            var addRow=new RowItem(8,new FieldItem("추가할 펫",species){Top=17,Bottom=0},new ControlItem(addPet,false)){Columns=new[]{-1f,0f},AlignEnd=true,Top=14};pets.Add(addRow);
            var speech=Sub();speech.Add(Css.H3("펫 말풍선"),new InlineItem(14,summaryEnabled,chatterEnabled));
            speech.Add(new RowItem(8,new FieldItem("안내 주기 (분)",minutes){Top=17,Bottom=0},new ControlItem(savePetSpeech,false),new ControlItem(previewPetSpeech,false)){Columns=new[]{-1f,0f,0f},AlignEnd=true,Top=14});
            speech.Add(Css.Hint("1~1,440분 사이로 설정하세요. 시간 알림은 확인할 때까지 말풍선에 남고, 펫을 끄면 알림창으로 알려드립니다."));pets.Add(speech);
            var life=Sub();life.Add(Css.H3("침대 · 장난감 · 일기"),new InlineItem(14,bedEnabled,toyEnabled),Css.Hint("밤 11시~아침 6시 또는 10분 자리 비움 후 펫이 침대에서 자요."),new RowItem(8,new FieldItem("일기 쓰는 시간",diaryTime){Top=0,Bottom=0},new ControlItem(openDiary,false)){Columns=new[]{-1f,0f},AlignEnd=true,Top=14},Css.Hint("이 시간이 지나면 펫이 그날 하루를 일기로 남겨요. 퇴근 전에 맞춰 두면 좋아요."));pets.Add(life);
            var bond=Sub();bond.Add(Css.H3("호감도 · 간식"),Css.P("할 일·일정을 끝내고, 쓰다듬고, 함께 놀수록 펫과 가까워져요. 단계가 오르면 말투와 대사가 바뀌어요."),affinityList,snackStatus,new RowItem(8,new FieldItem("나를 부르는 호칭",userTitle){Top=0,Bottom=0},new ControlItem(saveTitle,false)){Columns=new[]{-1f,0f},AlignEnd=true,Top=14},Css.Hint("‘가족’ 단계가 되면 펫이 이 호칭으로 불러요."));pets.Add(bond);
            pets.Add(petsStatus);petGroup.Add(pets);Body.Add(petGroup);
            // 단축키 · 바탕화면 위젯
            keyGroup=new GroupItem("단축키 · 바탕화면 위젯",false);var keys=Section();
            keys.Add(Css.H3("창 보이기 · 숨기기 단축키"),Css.P("어디서든 단축키로 창을 숨기거나 다시 열 수 있어요. 숨겨도 위젯과 알림은 계속 작동합니다."),new CssCheck(hotkeyEnabled,12));
            var mods=new BoxItem();mods.Add(new TextItem("조합키",11,700,DesktopTheme.Ink){Bottom=11});var modRow=new InlineItem(12,ctrl,alt,shift){RowGap=10,Bottom=10};mods.Add(modRow);
            var keyField=new FieldItem("기본키",hotkeyKey){Bottom=0};var grid=new RowItem(15,mods,keyField){Columns=new[]{-1f,110f},AlignEnd=true,Top=18,Bottom=14};keys.Add(grid);
            var actions=new InlineItem(7,preview,resetHotkey,saveHotkey){SplitFirst=true};keys.Add(actions);
            hotkeyStatus.Top=hotkeyStatus.Bottom=Css.Px(11);keys.Add(hotkeyStatus);
            var widget=Section();widget.RuleTop=true;widget.PadTop=18;widget.Add(Css.H3("바탕화면 위젯"),Css.P("작은 달력과 일정을 바탕화면에 띄워두세요."),new InlineItem(8,toggleWidget),new InlineItem(12,widgetTopmost,widgetLocked){Top=12});
            keyGroup.Add(keys,widget);Body.Add(keyGroup);
            // 일정 알림
            notifyGroup=new GroupItem("일정 알림",false);var notify=Section();
            notify.Add(Css.H3("일정 알림"),notificationDescription,new InlineItem(8,enableNotifications,testNotification),permissionStatus,new CssCheck(notificationSound,12),new FieldItem("새 일정의 기본 알림",defaultReminder){Top=17,Bottom=0});
            notifyGroup.Add(notify);Body.Add(notifyGroup);
            // 데이터 · 백업
            dataGroup=new GroupItem("데이터 · 백업",false);var data=Section();
            data.Add(Css.H3("소중한 기록, 안전하게"),Css.P("일정, 할 일, 캘린더 설정, 펫·위젯 설정, 스티커 메모, 펫 일기를 함께 백업합니다."),new InlineItem(8,exportBackup,importBackup),Css.Hint("복원하면 현재 기록을 교체합니다. 교체 전 일정과 할 일은 자동 백업에 남습니다."),
                Css.H3("정기 백업"),Css.P("고른 폴더(예: 클라우드 드라이브 폴더)에 위 통합 백업 파일을 자동으로 만들어요. 최근 10개만 남겨요."),
                new RowItem(8,new FieldItem("백업 주기",backupInterval){Top=17,Bottom=0},new ControlItem(chooseBackupFolder,false),new ControlItem(backupNow,false)){Columns=new[]{-1f,0f,0f},AlignEnd=true,Top=6},backupStatus,
                Css.H3("다른 캘린더와 주고받기"),Css.P("구글 캘린더, 아웃룩, 애플 캘린더의 .ics 파일을 가져와 지금 일정에 더하거나, 내 일정을 .ics로 내보냅니다."),new InlineItem(8,importIcs,exportIcs),Css.Hint("구글 캘린더: 설정 → 가져오기 및 내보내기 → 내보내기 (zip을 풀면 .ics). 이미 있는 같은 일정은 건너뜁니다."));
            dataGroup.Add(data);Body.Add(dataGroup);
            // 화면
            screenGroup=new GroupItem("화면",false);var screen=Section();screen.Add(Css.H3("글씨"),new FieldItem("글씨 크기",textScale){Top=17,Bottom=0},new FieldItem("글꼴",fontFamily,"캘린더 창, 위젯, 펫 말풍선, 스티커 메모에 쓰는 글꼴이에요."){Top=17,Bottom=0},new CssCheck(boldText,12,16),Css.Hint("모든 글씨를 굵게 표시해요. 작은 글씨가 잘 안 보일 때 켜 보세요."));screenGroup.Add(screen);Body.Add(screenGroup);
            const string githubProfile="https://github.com/luke1546";
            var github=Css.Button("github.com/luke1546",BtnKind.Plain,10);
            github.Ink=Ui.C("#79694f");github.AccessibleName="개발자 GitHub 프로필 열기";
            github.Click+=delegate{
                try{Process.Start(new ProcessStartInfo(githubProfile){UseShellExecute=true});}
                catch(System.ComponentModel.Win32Exception){View.Toast("GitHub를 열지 못했어요",githubProfile,"error");}
            };
            Body.Add(new InlineItem(0,github){Top=10});
            FixedHeightCss=700;
            // Behaviour
            petsEnabled.CheckedChanged+=delegate{if(!syncing)UpdatePets(petsEnabled.Checked?"enable":"disable");};
            chatterEnabled.CheckedChanged+=delegate{if(!syncing)UpdatePets("configureChatter",null,new Dictionary<string,object>{{"chatterEnabled",chatterEnabled.Checked}});};
            addPet.Click+=delegate{UpdatePets("spawn",species.Value);};
            bedEnabled.CheckedChanged+=delegate{if(!syncing)UpdatePets("configureBed",null,new Dictionary<string,object>{{"bedEnabled",bedEnabled.Checked}});};
            openDiary.Click+=delegate{View.OpenDiary();};
            saveTitle.Click+=delegate{SaveTitle();};userTitle.Box.KeyDown+=delegate(object sender,KeyEventArgs k){if(k.KeyCode==System.Windows.Forms.Keys.Enter){k.Handled=k.SuppressKeyPress=true;SaveTitle();}};
            diaryTime.ValueChanged+=delegate{if(!syncing&&diaryTime.Value!="")UpdatePets("configureBed",null,new Dictionary<string,object>{{"diaryTime",diaryTime.Value}});};
            toyEnabled.CheckedChanged+=delegate{if(!syncing)UpdatePets("configureBed",null,new Dictionary<string,object>{{"toyEnabled",toyEnabled.Checked}});};
            summaryEnabled.CheckedChanged+=delegate{if(syncing)return;petSpeechDirty=true;minutes.Enabled=summaryEnabled.Checked;};
            minutes.ValueChanged+=delegate{if(!syncing)petSpeechDirty=true;};
            savePetSpeech.Click+=delegate{string invalid=minutes.Validity();if(invalid!=null){Validation.Report(minutes,invalid);return;}UpdatePets("configureSpeech",null,new Dictionary<string,object>{{"summaryEnabled",summaryEnabled.Checked},{"summaryIntervalMinutes",int.Parse(minutes.Text)}});};
            previewPetSpeech.Click+=delegate{UpdatePets("preview");};
            foreach(var c in new[]{hotkeyEnabled,ctrl,alt,shift})c.CheckedChanged+=delegate{if(!syncing)PreviewHotkey();};hotkeyKey.ValueChanged+=delegate{PreviewHotkey();};
            resetHotkey.Click+=delegate{RenderHotkey(new Hotkey());SetHotkeyStatus("기본값을 선택했습니다. ‘단축키 적용’을 누르면 저장됩니다.",false);};
            saveHotkey.Click+=SaveHotkey;
            toggleWidget.Click+=delegate{UpdateWidget(widgetPreference!=null&&(bool)widgetPreference["enabled"]?"hide":"show");};
            widgetTopmost.CheckedChanged+=delegate{if(!syncing)UpdateWidget("configure",new Dictionary<string,object>{{"topmost",widgetTopmost.Checked}});};
            widgetLocked.CheckedChanged+=delegate{if(!syncing)UpdateWidget("configure",new Dictionary<string,object>{{"locked",widgetLocked.Checked}});};
            enableNotifications.Click+=async delegate{await View.Commit(s=>{s.settings.desktopPopups=!s.settings.desktopPopups;});};
            testNotification.Click+=async delegate{View.Toast("알림이 잘 도착했어요","펫 캘린더가 다가오는 일정을 알려드립니다.","",15000);try{await View.Api("POST","/api/desktop/notification-test",new Dictionary<string,object>());}catch(Exception error){View.Toast("데스크톱 알림을 표시하지 못했어요",error.Message,"error");}};
            notificationSound.CheckedChanged+=async delegate{if(syncing)return;bool value=notificationSound.Checked;if(!await View.Commit(s=>{s.settings.notificationSound=value;}))Sync();};
            defaultReminder.ValueChanged+=async delegate{if(syncing)return;string value=defaultReminder.Value;await View.Commit(s=>{s.settings.defaultReminder=value=="null"?(int?)null:int.Parse(value);});};
            boldText.CheckedChanged+=async delegate{if(syncing)return;bool value=boldText.Checked;if(!await View.Commit(s=>{s.settings.boldText=value;}))Sync();};
            fontFamily.ValueChanged+=async delegate{if(syncing)return;string value=fontFamily.Value;if(!await View.Commit(s=>{s.settings.fontFamily=value;}))Sync();};
            textScale.ValueChanged+=async delegate{if(syncing)return;int value=int.Parse(textScale.Value);if(!await View.Commit(s=>{s.settings.textScale=value;}))Sync();};
            exportBackup.Click+=ExportBackup;importBackup.Click+=ImportBackup;
            importIcs.Click+=delegate{string file;using(var dialog=new OpenFileDialog{Filter="iCalendar 파일 (*.ics)|*.ics|모든 파일 (*.*)|*.*",CheckFileExists=true}){if(dialog.ShowDialog(this)!=DialogResult.OK)return;file=dialog.FileName;}View.ImportIcs(file);};
            exportIcs.Click+=delegate{View.ExportIcs(this);};
            backupInterval.ValueChanged+=delegate{if(syncing)return;View.prefs.Value.backupInterval=backupInterval.Value;View.prefs.Save();
                if(backupInterval.Value!="off"&&String.IsNullOrEmpty(View.prefs.Value.backupFolder))ChooseBackupFolder();else if(View.AutoBackupDue())FireBackup(false);RenderBackupStatus();};
            chooseBackupFolder.Click+=delegate{ChooseBackupFolder();};
            backupNow.Click+=delegate{if(String.IsNullOrEmpty(View.prefs.Value.backupFolder)){ChooseBackupFolder();if(String.IsNullOrEmpty(View.prefs.Value.backupFolder))return;}FireBackup(true);};
            RenderBackupStatus();
            Sync();RenderHotkey(View.state.settings.hotkey);RefreshHotkeyStatus();UpdateWidget(null);UpdatePets(null);
        }
        internal void RenderUpdateProgress(){
            var progress=host==null?null:host.UpdateStatus;
            bool visible=progress!=null;
            bool relayout=updateProgressItem.Visible!=visible;
            updateProgressItem.Visible=visible;
            checkUpdates.Enabled=!checkingUpdates&&!visible;
            if(!visible)updateStatus.Set("현재 버전 v"+DesktopHost.AppVersion);
            else{
                string status=progress.Stage==UpdateStage.Installing?"설치 중 · 완료 후 다시 열려요":
                    progress.Stage==UpdateStage.Verifying?"파일 확인 중":
                    progress.Percent.HasValue?"다운로드 중 · "+progress.Percent.Value+"%":"다운로드 중";
                updateStatus.Set(status);
                var style=progress.Percent.HasValue?ProgressBarStyle.Continuous:ProgressBarStyle.Marquee;
                if(updateProgress.Style!=style)updateProgress.Style=style;
                if(progress.Percent.HasValue)updateProgress.Value=progress.Percent.Value;
            }
            if(relayout)Body.Reflow();
            else Body.Invalidate();
        }
        async void CheckUpdates(object sender,EventArgs e){
            checkingUpdates=true;RenderUpdateProgress();
            try {
                var latest=await ReleaseUpdates.Check();
                if(IsDisposed)return;

                var current=DesktopHost.AppVersion;
                if(latest!=null&&latest<=current){
                    MessageBox.Show(this,"최신 버전 v"+current+"을 사용 중이에요.","업데이트 확인");
                    return;
                }
                if(latest!=null&&host!=null&&host.CanInstallUpdate){
                    var install=MessageBox.Show(this,"v"+latest+"로 지금 업데이트할까요? 설치 후 펫 캘린더가 다시 열려요.","업데이트 확인",MessageBoxButtons.YesNo,MessageBoxIcon.Information);
                    if(install==DialogResult.Yes)await host.InstallUpdate(latest);
                    return;
                }
                string message=latest==null
                    ?"앱에서 업데이트를 확인하지 못했어요. 브라우저에서 최신 릴리스를 확인할까요?"
                    :"v"+latest+" 업데이트가 있어요. 다운로드 페이지를 열까요?";
                var answer=MessageBox.Show(this,message,"업데이트 확인",MessageBoxButtons.YesNo,latest==null?MessageBoxIcon.Warning:MessageBoxIcon.Information);
                if(answer==DialogResult.Yes)ReleaseUpdates.OpenDownloadPage(this);
            }finally{checkingUpdates=false;if(!IsDisposed)RenderUpdateProgress();}
        }
        void ChooseBackupFolder(){
            using(var dialog=new FolderBrowserDialog{Description="정기 백업 파일을 저장할 폴더를 고르세요.",ShowNewFolderButton=true,SelectedPath=View.prefs.Value.backupFolder??""}){
                if(dialog.ShowDialog(this)!=DialogResult.OK){RenderBackupStatus();return;}
                View.SetBackupFolder(dialog.SelectedPath);
            }
            if(View.AutoBackupDue())FireBackup(false);RenderBackupStatus();
        }
        async void FireBackup(bool manual){await View.RunAutoBackup(manual);RenderBackupStatus();}
        internal void RenderBackupStatus(){
            var p=View.prefs.Value;syncing=true;try{backupInterval.Value=p.backupInterval;}finally{syncing=false;}
            DateTime last;string when=DateTime.TryParse(p.lastAutoBackup,CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out last)?last.ToLocalTime().ToString("M월 d일 HH:mm",CultureInfo.GetCultureInfo("ko-KR")):"아직 없음";
            backupStatus.Set(String.IsNullOrEmpty(p.backupFolder)?"백업 폴더를 고르지 않았어요.":"폴더: "+p.backupFolder+"\n마지막 백업: "+when+(p.backupInterval=="off"?" · 정기 백업 꺼짐":""));
            if(IsHandleCreated)Body.Reflow();
        }
        void SaveTitle(){string value=userTitle.Text.Trim();if(value.Length==0){Validation.Report(userTitle,"호칭을 적어 주세요.");return;}UpdatePets("configureBed",null,new Dictionary<string,object>{{"title",value}});View.Toast("호칭을 바꿨어요","‘가족’이 된 펫이 이제 ‘"+value+"’(이)라고 불러요.");}
        // "초코 · 친구 ♥ 72%" per pet, from the pets status.
        void RenderAffinity(Dictionary<string,object> result){
            object raw;var lines=new List<string>();
            if(result!=null&&result.TryGetValue("affinity",out raw)){var items=raw as object[]??(raw is System.Collections.ArrayList?((System.Collections.ArrayList)raw).ToArray():new object[0]);
                foreach(var o in items.OfType<Dictionary<string,object>>()){object n,l,pc,h,f;o.TryGetValue("name",out n);o.TryGetValue("label",out l);o.TryGetValue("percent",out pc);o.TryGetValue("hearts",out h);o.TryGetValue("fed",out f);int lv=Number(o,"level");
                    lines.Add("• "+n+" · "+l+(h as string!=""?" "+h:"")+(lv<5?"  ("+pc+"%)":"")+(f is bool&&(bool)f?"  · 배불러요":""));}}
            affinityList.Set(lines.Count==0?"함께하는 펫이 없어요.":String.Join("\n",lines));
            snackStatus.Set("간식 "+Number(result,"snacks")+"개 ·할 일이나 일정을 끝내면 하나씩 생겨요. 펫을 우클릭해서 줄 수 있고, 한 번 먹으면 10분 뒤에 또 먹어요.");
            object t;if(result!=null&&result.TryGetValue("title",out t)&&t is string&&!userTitle.Focused)userTitle.Text=(string)t;
        }
        static BoxItem Section(){return new BoxItem{PadTop=6,PadBottom=16};}
        static BoxItem Sub(){return new BoxItem{RuleTop=true,Top=20,PadTop=18};}
        public void Reveal(string section){
            if(section=="updates"){Body.Scroll.Offset=0;Body.Reflow();}
            else if(section=="notifications"){notifyGroup.Open=true;Relayout();Body.Scroll.Offset=notifyGroup.Bounds.Y;Body.Scroll.Clamp();Body.Reflow();}
        }
        public override void StateChanged(){Sync();Relayout();}
        // renderNotifications() and the settings echoes from render().
        void Sync(){
            syncing=true;try{
                var settings=View.state.settings;bool enabled=settings.desktopPopups;
                notificationDescription.Set("창을 숨겨도 알려드립니다. 데스크톱 펫을 켜면 펫의 말풍선으로, 끄면 알림창으로 표시합니다. 알림은 확인할 때까지 유지됩니다. PC 절전 중에는 지연될 수 있으며, 종일 일정은 오전 9시 기준입니다.");
                enableNotifications.Text=enabled?"데스크톱 알림 끄기":"데스크톱 알림 켜기";
                permissionStatus.Set(enabled?"확인할 때까지 알림 유지 · 알림을 누르면 해당 일정을 엽니다.":"화면 안 알림만 사용합니다. 데스크톱 알림은 언제든 켤 수 있어요.");
                notificationSound.Checked=settings.notificationSound;defaultReminder.Value=Css.ReminderKey(settings.defaultReminder);textScale.Value=settings.textScale.ToString();fontFamily.Value=settings.fontFamily??"default";boldText.Checked=settings.boldText;
            }finally{syncing=false;}
            if(IsHandleCreated)Body.Reflow();
        }
        Hotkey Draft(){return new Hotkey{enabled=hotkeyEnabled.Checked,modifiers=(ctrl.Checked?2:0)|(alt.Checked?1:0)|(shift.Checked?4:0),key=int.Parse(hotkeyKey.Value)};}
        void PreviewHotkey(){var value=Draft();preview.Text=value.enabled?Rules.HotkeyLabel(value):"사용 안 함";foreach(Control c in new Control[]{ctrl,alt,shift,hotkeyKey})c.Enabled=value.enabled;}
        void RenderHotkey(Hotkey value){syncing=true;try{hotkeyEnabled.Checked=value.enabled;ctrl.Checked=(value.modifiers&2)!=0;alt.Checked=(value.modifiers&1)!=0;shift.Checked=(value.modifiers&4)!=0;hotkeyKey.Value=value.key.ToString();}finally{syncing=false;}PreviewHotkey();}
        void SetHotkeyStatus(string text,bool error){hotkeyStatus.Set(text);hotkeyStatus.Color=error?Ui.C("#b64238"):Ui.C("#79694f");if(IsHandleCreated)Body.Reflow();}
        async void RefreshHotkeyStatus(){
            try{var status=await View.Api("GET","/api/hotkey");string error=status["error"] as string;SetHotkeyStatus(!String.IsNullOrEmpty(error)?error:(bool)status["active"]?"사용 중 · "+status["label"]:"창 단축키가 꺼져 있습니다.",!String.IsNullOrEmpty(error));}
            catch(Exception error){SetHotkeyStatus(error.Message,true);}
        }
        async void SaveHotkey(object sender,EventArgs e){
            if(View.Saving)return;Hotkey value=Draft();
            try{Rules.ValidateHotkey(value);}catch(Exception error){SetHotkeyStatus(error.Message,true);return;}
            saveHotkey.Enabled=false;SetHotkeyStatus("단축키 적용 중…",false);
            try{
                if(await View.Commit(s=>{s.settings.hotkey=value;},true)){RenderHotkey(View.state.settings.hotkey);RefreshHotkeyStatus();View.Toast(value.enabled?"창 단축키를 설정했어요":"창 단축키를 껐어요",value.enabled?Rules.HotkeyLabel(value):"다른 프로그램에서 이 키를 다시 사용할 수 있습니다.");}
                else SetHotkeyStatus(View.LastError,true);
            }finally{if(!IsDisposed)saveHotkey.Enabled=true;}
        }
        static bool Flag(Dictionary<string,object> d,string key){object v;return d!=null&&d.TryGetValue(key,out v)&&v is bool&&(bool)v;}
        static int Number(Dictionary<string,object> d,string key){object v;return d!=null&&d.TryGetValue(key,out v)&&v!=null?Convert.ToInt32(v):0;}
        public async void UpdatePets(string action,string speciesId=null,Dictionary<string,object> values=null){
            if(petsSaving){if(action==null)petsRefreshPending=true;return;}
            petsSaving=true;var controls=new Control[]{petsEnabled,species,addPet,summaryEnabled,minutes,savePetSpeech,previewPetSpeech,chatterEnabled};foreach(var c in controls)c.Enabled=false;
            try{
                Dictionary<string,object> result;
                if(action==null)result=await View.Api("GET","/api/pets");
                else{var body=new Dictionary<string,object>{{"action",action}};if(speciesId!=null)body["species"]=speciesId;if(values!=null)foreach(var v in values)body[v.Key]=v.Value;result=await View.Api("POST","/api/pets",body);}
                if(IsDisposed)return;petsPreference=result;syncing=true;
                try{petsEnabled.Checked=Flag(result,"enabled");chatterEnabled.Checked=Flag(result,"chatterEnabled");bedEnabled.Checked=Flag(result,"bedEnabled");RenderAffinity(result);toyEnabled.Checked=Flag(result,"toyEnabled");object dt;if(result.TryGetValue("diaryTime",out dt)&&dt is string&&diaryTime.Value!=(string)dt)diaryTime.Value=(string)dt;if(action=="configureSpeech")petSpeechDirty=false;if(!petSpeechDirty){summaryEnabled.Checked=Flag(result,"summaryEnabled");minutes.Text=Number(result,"summaryIntervalMinutes").ToString();}}finally{syncing=false;}
                int count=Number(result,"count");petsStatus.Set(Flag(result,"enabled")?(count>0?"펫 "+count+"마리와 함께하고 있어요.":"데스크톱 펫이 켜져 있어요. 원하는 펫을 추가해 보세요."):"데스크톱 펫이 꺼져 있습니다.");
            }catch(Exception error){if(IsDisposed)return;syncing=true;petsEnabled.Checked=Flag(petsPreference,"enabled");syncing=false;View.Toast("데스크톱 펫을 확인해 주세요",error.Message,"error");}
            finally{
                petsSaving=false;
                if(!IsDisposed){syncing=true;chatterEnabled.Checked=petsPreference==null||Flag(petsPreference,"chatterEnabled");syncing=false;chatterEnabled.Enabled=true;petsEnabled.Enabled=true;
                    species.Enabled=addPet.Enabled=Flag(petsPreference,"enabled");summaryEnabled.Enabled=true;minutes.Enabled=summaryEnabled.Checked;savePetSpeech.Enabled=true;previewPetSpeech.Enabled=Flag(petsPreference,"enabled")&&Number(petsPreference,"count")>0;Body.Reflow();
                    if(petsRefreshPending){petsRefreshPending=false;BeginInvoke(new Action(()=>UpdatePets(null)));}}
            }
        }
        public async void UpdateWidget(string action,Dictionary<string,object> values=null){
            if(widgetSaving)return;widgetSaving=true;var controls=new Control[]{toggleWidget,widgetTopmost,widgetLocked};foreach(var c in controls)c.Enabled=false;
            try{
                Dictionary<string,object> result;
                if(action==null)result=await View.Api("GET","/api/widget");
                else{var body=new Dictionary<string,object>{{"action",action}};if(values!=null)foreach(var v in values)body[v.Key]=v.Value;result=await View.Api("POST","/api/widget",body);}
                if(IsDisposed)return;widgetPreference=result;syncing=true;try{toggleWidget.Text=Flag(result,"enabled")?"위젯 닫기":"위젯 열기";widgetTopmost.Checked=Flag(result,"topmost");widgetLocked.Checked=Flag(result,"locked");}finally{syncing=false;}
            }catch(Exception error){if(IsDisposed)return;if(widgetPreference!=null){syncing=true;widgetTopmost.Checked=Flag(widgetPreference,"topmost");widgetLocked.Checked=Flag(widgetPreference,"locked");syncing=false;}View.Toast("위젯 설정을 확인해 주세요",error.Message,"error");}
            finally{widgetSaving=false;if(!IsDisposed){foreach(var c in controls)c.Enabled=true;Body.Reflow();}}
        }
        async void ExportBackup(object sender,EventArgs e){
            Dictionary<string,object> backup;
            try{backup=await View.Api("GET","/api/backup");}catch(Exception error){View.Toast("백업하지 못했어요",error.Message,"error");return;}
            using(var dialog=new SaveFileDialog{FileName="펫캘린더-백업-"+Rules.Key(DateTime.Today)+".json",Filter="JSON 파일 (*.json)|*.json",DefaultExt="json",AddExtension=true,OverwritePrompt=true}){
                if(dialog.ShowDialog(this)!=DialogResult.OK)return;
                try{File.WriteAllText(dialog.FileName,JsonPretty.Write(backup),new UTF8Encoding(false));View.Toast("백업 파일을 내보냈어요","저장한 위치에서 백업 파일을 확인해 주세요.");}
                catch(Exception error){View.Toast("백업하지 못했어요",error.Message,"error");}
            }
        }
        async void ImportBackup(object sender,EventArgs e){
            string file;using(var dialog=new OpenFileDialog{Filter="JSON 파일 (*.json)|*.json",CheckFileExists=true}){if(dialog.ShowDialog(this)!=DialogResult.OK)return;file=dialog.FileName;}
            try{
                if(new FileInfo(file).Length>5*1024*1024)throw new AppError(400,"백업 파일은 5MB 이하여야 합니다.");
                string text=File.ReadAllText(file,Encoding.UTF8).TrimStart('﻿');Dictionary<string,object> backup;
                try{backup=Codec.Object(text);}catch{throw new AppError(400,"올바른 JSON 백업 파일이 아닙니다.");}
                if(backup==null)throw new AppError(400,"지원하는 펫 캘린더 백업 파일이 아닙니다.");
                bool combined=backup.ContainsKey("calendar")&&backup["calendar"]!=null;
                var imported=Rules.Validate(Codec.Json(combined?backup["calendar"]:backup));
                if(!await View.Confirm("백업을 복원할까요?","일정 "+imported.events.Length+"개, 할 일 "+imported.tasks.Length+"개로 현재 기록을 교체합니다.\n교체 전 기록은 이 PC의 자동 백업에 보관합니다.","복원"))return;
                if(combined){
                    if(View.Saving)return;backup["expectedRevision"]=View.state.revision;
                    var response=await View.CallApi("POST","/api/backup",Codec.Json(backup),false);
                    if(response.status!=200){var o=Codec.Object(Codec.Json(response.body));throw new Exception(o!=null&&o.ContainsKey("error")?o["error"] as string:"백업을 복원하지 못했습니다.");}
                    View.state=(CalendarState)response.body;View.Render();UpdateWidget(null);UpdatePets(null);View.Toast("백업을 복원했어요",backup.ContainsKey("notes")?"일정, 할 일, 펫·위젯 설정, 스티커 메모, 펫 일기를 불러왔습니다.":"일정, 할 일, 펫과 위젯 설정을 불러왔습니다. (이 백업에는 메모와 일기가 없어 지금 것을 그대로 두었어요.)");
                }else if(await View.Commit(s=>{s.events=imported.events;s.tasks=imported.tasks;s.settings=imported.settings;}))View.Toast("백업을 복원했어요","일정과 할 일, 설정을 불러왔습니다.");
            }catch(Exception error){View.Toast("백업 파일을 확인해 주세요",error.Message,"error",10000);}
        }
    }
    // JSON.stringify(value,null,2) for the backup file.
    public static class JsonPretty {
        public static string Write(object value){var b=new StringBuilder();Emit(Codec.Serializer().DeserializeObject(Codec.Json(value)),b,0);return b.ToString();}
        static void Emit(object v,StringBuilder b,int depth){
            var dict=v as Dictionary<string,object>;var list=v as object[];string pad=new string(' ',depth*2+2),close=new string(' ',depth*2);
            if(dict!=null){if(dict.Count==0){b.Append("{}");return;}b.Append("{\n");int i=0;foreach(var p in dict){b.Append(pad).Append(Codec.Json(p.Key)).Append(": ");Emit(p.Value,b,depth+1);if(++i<dict.Count)b.Append(',');b.Append('\n');}b.Append(close).Append('}');return;}
            if(list!=null){if(list.Length==0){b.Append("[]");return;}b.Append("[\n");for(int i=0;i<list.Length;i++){b.Append(pad);Emit(list[i],b,depth+1);if(i<list.Length-1)b.Append(',');b.Append('\n');}b.Append(close).Append(']');return;}
            b.Append(v==null?"null":Codec.Json(v));
        }
    }
}
