// Start-up time, memory, idle CPU and drawing times of a PetCalendar.exe, on sample data in a temp folder.
//   node tests/perf.mjs <PetCalendar.exe> [folder for calendar.png]
import {spawn,execFileSync} from 'node:child_process';
import {createInterface} from 'node:readline';
import {mkdtempSync,mkdirSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';

const [,,exe,captures]=process.argv;
const wait=ms=>new Promise(r=>setTimeout(r,ms));
const key=n=>{const d=new Date();d.setDate(d.getDate()+n);return [d.getFullYear(),d.getMonth()+1,d.getDate()].map(x=>String(x).padStart(2,'0')).join('-');};
const event=(id,title,day,extra={})=>({id,title,startDate:key(day),endDate:key(day),startTime:'10:00',endTime:'11:00',category:'work',note:'',repeat:'none',repeatUntil:'',reminder:null,pinned:false,pinnedDate:'',completedDates:[],excludedDates:[],...extra});
function sample(){
  const kinds=['work','meeting','deadline','personal'];
  const events=[event('a','팀 회의',0,{category:'meeting',repeat:'weekly'}),event('b','보고서 정리',0,{startTime:'14:00',endTime:'15:00',note:'3분기 수치 확인'}),event('c','자료 제출',3,{category:'deadline',startTime:'16:00',endTime:'',pinned:true,pinnedDate:key(3)}),event('d','산책하기',5,{category:'personal',startTime:'',endTime:''}),event('e','여행',7,{endDate:key(10),category:'personal',startTime:'',endTime:''})];
  for(let i=0;i<120;i++)events.push(event('x'+i,'일정 '+i+' 확인하기',-45+i*3%90,{category:kinds[i%4],startTime:String(8+i%11).padStart(2,'0')+':30',endTime:'',completedDates:i%3?[]:[key(-45+i*3%90)]}));
  const tasks=['택배 반품 신청','오늘 할 일 정리하기','우유 사기'].map((title,i)=>({id:'t'+i,title,dueDate:i?'':key(1),createdAt:'2026-01-0'+(i+1)+'T00:00:00.000Z',done:i===2}));
  return {version:1,revision:3,updatedAt:'2026-01-01T00:00:00.000Z',events,tasks,settings:{hideCompleted:false,notifications:false,desktopPopups:false,notificationSound:false,defaultReminder:null,textScale:0,fontFamily:'default',boldText:false,categories:[],hiddenCategories:[],hotkey:{enabled:false,modifiers:1,key:192}}};
}
const usage=pid=>{const [cpu,priv,ws]=execFileSync('powershell',['-NoProfile','-Command',`$p=Get-Process -Id ${pid};"$($p.TotalProcessorTime.TotalMilliseconds) $($p.PrivateMemorySize64) $($p.WorkingSet64)"`],{encoding:'utf8',windowsHide:true}).trim().split(' ').map(Number);return {cpu,privateMB:+(priv/1048576).toFixed(1),workingSetMB:+(ws/1048576).toFixed(1)};};

async function launch(work){
  const root=mkdtempSync(path.join(tmpdir(),'petcalendar-perf-')),data=path.join(root,'data');mkdirSync(data);
  writeFileSync(path.join(data,'calendar.json'),JSON.stringify(sample()));
  writeFileSync(path.join(data,'ui-state.json'),JSON.stringify({quickTourDone:true,hotkeyMoved:true,weekView:false,drafts:{}}));
  const started=performance.now();const child=spawn(exe,['--automation','--data-dir',data],{stdio:['pipe','pipe','pipe']});
  const waiting=[];let ready;const isReady=new Promise(r=>ready=r);const exited=new Promise(r=>child.on('exit',r));
  createInterface({input:child.stdout}).on('line',line=>{const m=JSON.parse(line);if(m.kind==='ready')ready(performance.now()-started);else if(m.kind==='fatal'){console.error(m.error);process.exit(1);}else waiting.shift()?.(m);});
  const call=request=>new Promise((resolve,reject)=>{const timer=setTimeout(()=>reject(new Error('No answer to '+request.action)),20000);waiting.push(m=>{clearTimeout(timer);resolve(m);});child.stdin.write(JSON.stringify(request)+'\n');});
  try{const ms=await Promise.race([isReady,wait(20000).then(()=>{throw new Error('The app did not become ready');})]);return await work?.({ms,call,pid:child.pid})??ms;}
  finally{child.stdin.end();await Promise.race([exited,wait(5000).then(()=>child.kill())]);rmSync(root,{recursive:true,force:true,maxRetries:5,retryDelay:200});}
}
const starts=[];for(let i=0;i<5;i++)starts.push(Math.round(await launch()));
const result=await launch(async({call,pid})=>{
  await wait(6000);const before=usage(pid),from=performance.now();await wait(10000);const after=usage(pid);
  const idle={...after,cpuPercentOfOneCore:+((after.cpu-before.cpu)/(performance.now()-from)*100).toFixed(2)};delete idle.cpu;
  if(captures)await call({action:'capture',path:path.join(captures,'calendar.png')});
  const {bench}=await call({action:'calendar-bench',width:1440,height:960});
  return {idle,afterBench:usage(pid),bench};
});
const sorted=[...starts].sort((a,b)=>a-b);
console.log(JSON.stringify({startMs:{median:sorted[2],all:starts},...result},null,1));
