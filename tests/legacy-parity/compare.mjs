// Sends the same random requests to the 4.x (C#) and 5.x (Rust) rules and compares the answers.
//   node compare.mjs <ModelHarness.exe> <model.exe> [cases] [seed]
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';

const [,,oldExe,newExe,casesArg='6000',seedArg='1']=process.argv;
let seed=Number(seedArg)>>>0;
const rnd=()=>{seed=(seed+0x6D2B79F5)>>>0;let t=seed;t=Math.imul(t^t>>>15,t|1);t^=t+Math.imul(t^t>>>7,t|61);return ((t^t>>>14)>>>0)/4294967296;};
const int=n=>Math.floor(rnd()*n),pick=a=>a[int(a.length)],chance=p=>rnd()<p,pad=(n,w=2)=>String(n).padStart(w,'0');

function client(exe){
  const child=spawn(exe,[],{windowsHide:true,stdio:['pipe','pipe','inherit']});const queue=[];
  createInterface({input:child.stdout}).on('line',l=>queue.shift()(JSON.parse(l)));
  const client={ms:{},call:data=>new Promise(r=>{const from=performance.now();queue.push(v=>{client.ms[data.action]=(client.ms[data.action]??0)+performance.now()-from;r(v);});child.stdin.write(JSON.stringify(data)+'\n');}),end:()=>child.stdin.end()};return client;
}
const day=(from='2019-01-01',days=5000)=>new Date(Date.parse(from)+int(days)*864e5).toISOString().slice(0,10);
const add=(key,n)=>new Date(Date.parse(key)+n*864e5).toISOString().slice(0,10);
const date=()=>chance(.15)?pick(['2024-02-29','2028-02-29','2024-01-31','2026-12-31','2026-08-31','1900-02-28','9999-12-01','1000-01-01']):day();
const time=()=>pad(int(24))+':'+pad(int(60));
const repeats=['none','daily','weekdays','weekly','biweekly','monthly','yearly','monthly:1:0','monthly:2:3','monthly:3:5','monthly:4:6','monthly:-1:5'];
const titles=['회의','업무 보고','가나다','Zebra','apple','Apple','힣','뷁 📌','10시','9시','회의실','ㄱ','漢字','a-b','ab',"it's <b>&"];
let ids=0;
function event(){
  const startDate=date(),span=chance(.6)?0:int(40),startTime=chance(.4)?'':time(),repeat=pick(repeats);
  let endTime=startTime&&chance(.7)?time():'';if(!span&&endTime&&endTime<startTime)endTime=startTime;
  const endDate=startDate>'9999'?startDate:add(startDate,span);
  const repeatUntil=repeat!=='none'&&startDate<'9999'&&chance(.5)?add(startDate,int(900)):'';
  const near=()=>startDate<'9999'?add(startDate,int(120)):startDate;
  return {id:'e'+(++ids),title:pick(titles)+(chance(.3)?int(20):''),startDate,endDate,startTime,endTime,category:pick(['work','meeting','deadline','personal']),
    note:chance(.3)?'메모, 줄;\n둘째\\줄 '+'가나 '.repeat(int(40)):'',repeat,repeatUntil,reminder:pick([null,0,10,30,60]),pinned:false,pinnedDate:'',
    completedDates:chance(.3)?[near(),near()]:[],excludedDates:repeat!=='none'&&chance(.4)?[near(),near(),near()]:[]};
}
function state(){
  return {version:1,revision:int(9),updatedAt:null,events:Array.from({length:int(4)},event),tasks:Array.from({length:int(3)},()=>({id:'t'+(++ids),title:pick(titles),dueDate:chance(.5)?'':date(),createdAt:'2026-01-01T00:00:00.000Z',done:chance(.5)})),
    settings:{hideCompleted:chance(.5),notifications:false,defaultReminder:pick([null,10]),hotkey:{enabled:true,modifiers:1,key:192}}};
}
// One wrong or unusual value somewhere, so both versions must agree on what they accept.
const odd=[null,undefined,0,1,-1,1.5,2.0,true,'','x',' ','2026-02-30','24:00','9:00','monthly:5:1','monthly:1:7','c-abc','#ffffff',[],{},['2026-01-01','2026-01-01'],['x'],[1],'가'.repeat(201),{enabled:true,modifiers:0,key:65},{enabled:true,modifiers:1,key:9},{enabled:true,modifiers:0,key:113},{enabled:false,modifiers:8,key:65},[{id:'c-a1',name:'운동',color:'#aabbcc'}],[{id:'c-A',name:'운동',color:'#aabbcc'}],['work'],['work','meeting','deadline','personal'],['work','work']];
function spoil(s){
  const target=pick([s,s.settings,...s.events,...s.tasks]);
  const extra=target===s.settings?['categories','hiddenCategories','textScale','fontFamily','boldText','desktopPopups','notificationSound']:[];
  const key=pick([...Object.keys(target),...extra]);const value=pick(odd);
  if(value===undefined)delete target[key];else target[key]=value;
  return s;
}
const zones=['Asia/Seoul','America/New_York','Europe/London','Korea Standard Time','Nowhere/Zone','Australia/Sydney','"Asia/Tokyo"'];
const compact=k=>k.replaceAll('-','');
function stamp(name,key){
  const form=int(4);const t=pad(int(24))+pad(int(60))+(chance(.8)?'00':pad(int(60)));
  if(form===0)return `${name};VALUE=DATE:${compact(key)}`;
  if(form===1)return `${name}:${compact(key)}T${t}Z`;
  if(form===2)return `${name}:${compact(key)}T${t}`;
  return `${name};TZID=${pick(zones)}:${compact(key)}T${t}`;
}
function ics(){
  const lines=['BEGIN:VCALENDAR'];
  for(let n=1+int(3);n--;){
    const start=chance(.2)?pick(['2024-02-29','2026-03-08','2026-11-01','2026-01-31']):day('2023-01-01',2000);
    lines.push(chance(.05)?'begin:vevent':'BEGIN:VEVENT');
    lines.push(chance(.03)?'DTSTART:garbage':stamp('DTSTART',start));
    if(chance(.5))lines.push(stamp('DTEND',add(start,int(4))));
    else if(chance(.6))lines.push('DURATION:'+pick(['PT1H','P1D','P1W','-P1D','P1DT2H3M4S','PT','P','P9999999D','P99999999999999999999D','1H','PT90M','P2M','PT1M2H','+PT5S']));
    if(chance(.9))lines.push('SUMMARY:'+pick([...titles,'쉼표\\, 세미\\; 줄\\n둘\\\\','  ','긴 제목 '.repeat(60),'나눔\r\n  이어짐']));
    if(chance(.3))lines.push('DESCRIPTION:설명\\n둘');if(chance(.3))lines.push('LOCATION;X="a:b":3층 회의실');
    if(chance(.1))lines.push('STATUS:'+pick(['CANCELLED','CONFIRMED',' cancelled ']));if(chance(.05))lines.push('RECURRENCE-ID:20260101');
    if(chance(.75)){
      const d=new Date(start+'T00:00:00Z'),code=['SU','MO','TU','WE','TH','FR','SA'][d.getUTCDay()],nth=Math.ceil(d.getUTCDate()/7);
      let rule=pick(['FREQ=DAILY','FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR','FREQ=WEEKLY','FREQ=WEEKLY;BYDAY='+code,'FREQ=WEEKLY;INTERVAL=2;BYDAY='+code,'FREQ=WEEKLY;BYDAY=MO,WE,FR','FREQ=WEEKLY;BYDAY=FR,TH,WE,TU,MO','FREQ=WEEKLY;INTERVAL=3','FREQ=MONTHLY','FREQ=MONTHLY;BYMONTHDAY='+d.getUTCDate(),`FREQ=MONTHLY;BYDAY=${nth}${code}`,`FREQ=MONTHLY;BYDAY=+${nth}${code}`,`FREQ=MONTHLY;BYDAY=-1${code}`,`FREQ=MONTHLY;BYDAY=${code};BYSETPOS=${nth}`,`FREQ=MONTHLY;BYDAY=${code}`,'FREQ=YEARLY','FREQ=YEARLY;BYMONTH='+(d.getUTCMonth()+1)+';BYMONTHDAY='+d.getUTCDate(),'FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1','FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-2','FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=1','FREQ=HOURLY','freq=weekly; interval = 1','FREQ=DAILY;BYHOUR=9','FREQ=DAILY;INTERVAL=x','INTERVAL=1']);
      if(chance(.3))rule+=';UNTIL='+pick([compact(add(start,int(400))),compact(add(start,int(400)))+'T'+pad(int(24))+'3000Z',compact(add(start,-3)),'bad']);
      else if(chance(.4))rule+=';COUNT='+pick([1,2,5,30,400,0,-1,'x']);
      lines.push('RRULE:'+rule);
      if(chance(.4))lines.push(stamp('EXDATE',add(start,int(15)))+(chance(.3)?','+compact(add(start,7)):''));
    }
    if(chance(.25))lines.push(pick([stamp('RDATE',add(start,int(20))),`RDATE;VALUE=PERIOD:${compact(add(start,3))}T010000Z/PT2H,${compact(add(start,4))}T010000Z/${compact(add(start,4))}T030000Z,${compact(add(start,5))}T010000Z/P9999999D`]));
    if(chance(.3))lines.push('BEGIN:VALARM','DTSTART:19990101','TRIGGER:-PT10M','END:VALARM');
    lines.push('END:VEVENT');
  }
  lines.push('END:VCALENDAR');return lines.join(chance(.8)?'\r\n':'\n');
}
const before=client(oldExe),after=client(newExe);const counts={};let failures=0;
const tidy=(kind,r)=>{
  // Which of several problems is reported first may differ; accepting or refusing may not.
  if(!r.ok)return {ok:false};
  if(kind==='ics-import')for(const e of r.result.events)e.id='';
  if(kind==='ics-export')r.result=r.result.replace(/DTSTAMP:\S+/g,'');
  return r;
};
async function compare(request){
  const [a,b]=await Promise.all([before.call(request),after.call(request)]);const kind=request.action;
  counts[kind]??={same:0,refused:0};if(!a.ok)counts[kind].refused++;const detail=[a.error,b.error];
  try{assert.deepEqual(tidy(kind,b),tidy(kind,a));counts[kind].same++;}
  catch(error){if(++failures<=6)console.log(`--- ${kind} ${detail}\n${JSON.stringify(request).slice(0,1800)}\n${error.message.slice(0,1500)}`);}
}
const cases=Number(casesArg);
for(let at=0;at<cases;at+=50){
  const batch=[];
  for(let i=0;i<50;i++){
    // 4.x stops repeats early in December 9999, so that month is left out.
    const from=pick([day(),day(),'2024-02-29','1900-02-28','1000-01-01']),to=add(from,int(420)),today=day();
    batch.push(()=>compare({action:'validate',state:state()}),()=>compare({action:'validate',state:spoil(state())}),
      ()=>compare({action:'occurrences',events:Array.from({length:1+int(5)},event).filter(e=>e.startDate<'9999'),from,to}),
      ()=>compare({action:'selected-dday',events:[{...event(),pinned:true,pinnedDate:chance(.5)?day():''}].filter(e=>e.startDate<'9999'),today}),
      ()=>compare({action:'ics-import',text:ics(),category:'work',reminder:pick([null,10])}),
      ()=>compare({action:'ics-export',events:Array.from({length:int(4)},event).filter(e=>e.startDate>'1900'&&e.startDate<'9999')}));
    const e=event();if(e.startDate>'1970'&&e.startDate<'9999')batch.push(()=>compare({action:'reminder',occurrence:{event:e,key:e.id,startDate:e.startDate,endDate:e.endDate}}));
  }
  for(const job of batch)await job();
}
before.end();after.end();
const round=o=>Object.fromEntries(Object.entries(o).map(([k,v])=>[k,Math.round(v)]));
console.log(JSON.stringify({seed:Number(seedArg),failures,counts,oldMs:round(before.ms),newMs:round(after.ms)}));process.exitCode=failures?1:0;
