// Checks that a data folder can go from 4.x to 5.x and back without losing anything.
//   node roundtrip.mjs <4.x PetCalendar.exe> <5.x PetCalendar.exe>
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
import {mkdtempSync,mkdirSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';

const [,,oldExe,newExe]=process.argv;
const root=mkdtempSync(path.join(tmpdir(),'petcalendar-roundtrip-')),data=path.join(root,'data');mkdirSync(data);

async function session(exe,change){
  const child=spawn(exe,['--automation','--data-dir',data],{stdio:['pipe','pipe','inherit']});
  const exited=new Promise(r=>child.on('exit',r)),waiting=new Map();let next=0,ready,fail;
  const started=new Promise((ok,no)=>{ready=ok;fail=no;});
  createInterface({input:child.stdout}).on('line',l=>{const m=JSON.parse(l);if(m.kind==='ready')ready();else if(m.kind==='fatal')fail(new Error(m.error));else{waiting.get(m.id)?.(m);waiting.delete(m.id);}});
  const call=q=>new Promise((ok,no)=>{const id=++next,t=setTimeout(()=>no(new Error('No answer: '+q.action)),15000);waiting.set(id,m=>{clearTimeout(t);ok(m);});child.stdin.write(JSON.stringify({id,...q})+'\n');});
  const limit=setTimeout(()=>fail(new Error('Did not start: '+exe)),20000);
  try{
    await started;clearTimeout(limit);
    const got=await call({action:'api',method:'GET',path:'/api/state'});assert.equal(got.status,200,JSON.stringify(got));
    let state=got.body;
    if(change){
      const put=await call({action:'api',method:'PUT',path:'/api/state',marker:'1',body:change(structuredClone(state))});
      assert.equal(put.status,200,JSON.stringify(put));state=put.body;
    }
    return state;
  }finally{
    clearTimeout(limit);child.stdin.end();
    if(await Promise.race([exited.then(()=>false),new Promise(r=>setTimeout(()=>r(true),6000))]))child.kill();
    await exited;
  }
}

const event=(id,extra={})=>({id,title:'일정 '+id+' 📌 "따옴표" <b>',startDate:'2026-01-31',endDate:'2026-02-02',startTime:'10:00',endTime:'11:30',category:'meeting',note:'첫 줄\n둘째 줄\\',repeat:'none',repeatUntil:'',reminder:10,pinned:false,pinnedDate:'',completedDates:[],excludedDates:[],...extra});
const file=()=>JSON.parse(readFileSync(path.join(data,'calendar.json'),'utf8'));
try{
  const first=await session(oldExe,s=>({...s,
    settings:{...s.settings,categories:[{id:'c-12345678',name:'운동',color:'#336699'}],hiddenCategories:['personal'],defaultReminder:null},
    events:[event('a'),event('b',{repeat:'monthly:-1:5',repeatUntil:'2027-01-31',startDate:'2026-01-30',endDate:'2026-01-30',excludedDates:['2026-02-27'],completedDates:['2026-01-30'],pinned:true,pinnedDate:'2026-03-27'}),event('c',{startTime:'',endTime:'',reminder:null,category:'c-12345678'})],
    tasks:[{id:'t1',title:'할 일 😀',dueDate:'2026-12-31',createdAt:'2026-01-01T00:00:00.000Z',done:true}]}));
  const oldFile=file();
  assert.deepEqual(await session(newExe),first,'5.x reads what 4.x wrote');
  assert.deepEqual(file(),oldFile,'opening alone changes nothing');
  const second=await session(newExe,s=>{s.events.push(event('d',{repeat:'weekdays',startDate:'2026-02-02'}));s.tasks[0].done=false;return s;});
  const newFile=file();
  assert.deepEqual(Object.keys(newFile),Object.keys(oldFile));assert.deepEqual(Object.keys(newFile.settings),Object.keys(oldFile.settings));
  assert.deepEqual(Object.keys(newFile.events.at(-1)),Object.keys(oldFile.events[0]));
  assert.deepEqual(await session(oldExe),second,'4.x reads what 5.x wrote');
  assert.equal(second.events.length,4);assert.equal(second.revision,first.revision+1);
  console.log('roundtrip ok: 4.x -> 5.x -> 4.x, revision',second.revision);
}finally{rmSync(root,{recursive:true,force:true,maxRetries:5,retryDelay:200});}
