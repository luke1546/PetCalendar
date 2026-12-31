// Puts the walk together from pieces of the original drawings, one picture for each moment of a step.
// node walk.js <cells: 64 x 157 x 157 RGBA> <out: COUNT x 157 x 157, premultiplied, without the tail> <COUNT>
const fs=require('fs'),[,,from,to,COUNT]=process.argv,raw=fs.readFileSync(from);
const C=157,W=260,H=230,OX=52,OY=52,GROUND=137;       // one cell, the drawing area, the cell in it
const clamp=(v,a,b)=>Math.min(b,Math.max(a,v)),smooth=(a,b,v)=>{v=clamp((v-a)/(b-a),0,1);return v*v*(3-2*v)},mix=(a,b,t)=>a+(b-a)*t;
const cells=[];
const px=()=>new Float32Array(C*C*4);
function sample(s,x,y,o){                              // bilinear, premultiplied
  const x0=Math.floor(x),y0=Math.floor(y),fx=x-x0,fy=y-y0;o[0]=o[1]=o[2]=o[3]=0;
  for(let j=0;j<2;j++)for(let i=0;i<2;i++){const X=x0+i,Y=y0+j;if(X<0||Y<0||X>=C||Y>=C)continue;
    const w=(i?fx:1-fx)*(j?fy:1-fy),k=(Y*C+X)*4;for(let c=0;c<4;c++)o[c]+=s[k+c]*w}
}
const T=[0,0,0,0];
function over(out,X,Y,c){const k=(Y*W+X)*4,a=1-c[3]/255;for(let i=0;i<4;i++)out[k+i]=c[i]+out[k+i]*a}
function warp(out,src,box,back){                       // back: where a drawn point comes from
  for(let y=box[1];y<box[3];y++)for(let x=box[0];x<box[2];x++){const p=back(x,y);sample(src,p[0],p[1],T);if(T[3]>1)over(out,x+OX,y+OY,T)}
}
const only=(s,f)=>{const o=px();for(let y=0;y<C;y++)for(let x=0;x<C;x++)if(f(x,y))for(let c=0;c<4;c++)o[(y*C+x)*4+c]=s[(y*C+x)*4+c];return o};

// ---- Legs: the drawn ones. The paw moves as it is; only the part above it slants, up to a hip that stays.
const HIP=94,ANKLE=123;
function leg(out,src,box,[dx,up],top=0,shift=0,over_=null){     // top: above it a hidden leg goes on as it is there
  const lean=y=>{const u=clamp((y-HIP)/(ANKLE-HIP),0,1);return mix(u,smooth(0,1,u),.5)};
  for(let y=HIP;y<GROUND+3;y++){
    const sy=y>=ANKLE-up?y+up:HIP+(y-HIP)*(ANKLE-HIP)/(ANKLE-up-HIP),sx=dx*lean(sy)+shift;
    for(let x=Math.floor(box[0]+sx)-1;x<=Math.ceil(box[1]+sx)+1;x++){
      const u=x-sx;if(u<box[0]||u>box[1])continue;
      sample(src,u,Math.max(sy,top),T);if(T[3]<2)continue;
      if(over_&&y<109&&T[0]<215&&over_(x,y))continue;             // in front of the body: no outline on its coat
      over(out,x+OX,y+OY,T)}}
}
class Walk{
  constructor(){
    const w=cells[11];
    const tail=(x,y)=>x+y<124&&x<53,rump=(x,y)=>y<97||x>=(y<105?42+(y-98)*.55:45.9+(y-105)*.16),chest=(x,y)=>y<98||y<=116-(x-108)*1.08;
    this.walkTail=only(w,tail);
    this.walkBody=only(w,(x,y)=>!tail(x,y)&&rump(x,y)&&(x<113||chest(x,y))&&(y<107||x>=113||(x>64&&x<88&&y<113)));
    // The legs lie under the body. Where one leaves the edge of the body bare, a dark rim shows instead.
    const b=this.walkBody,bright=(x,y)=>b[(y*C+x)*4+3]>200&&b[(y*C+x)*4]>200;this.rim=px();
    for(let y=95;y<112;y++)for(let x=2;x<113;x++){let near=false;for(let j=-2;j<3;j++)for(let i=-2;i<3;i++)near||=Math.abs(i)+Math.abs(j)<4&&bright(x+i,y+j);if(near)this.rim.set([36,13,9,255],(y*C+x)*4)}
    for(let y=107;y<112;y++)for(let x=85;x<92;x++)this.rim.set([36,13,9,255],(y*C+x)*4);
    for(let y=97;y<108;y++)for(let x=0;x<56;x++)if(!bright(x,y))b.fill(0,(y*C+x)*4,(y*C+x)*4+4);
    // Each leg in two drawings: gathered under the body and stretched away from it.
    const v=cells[13];this.onCoat=(x,y)=>{x=Math.round(x);y=Math.round(y);return x>=0&&y>=0&&x<C&&y<C&&bright(x,y)};
    this.legs={
      hind:[{src:only(v,(x,y)=>x>=18&&(y<104?x<50:y<=116?x<=73-Math.max(0,y-108)*2.7:x<=43)),box:[18,73],foot:32,shift:4},
            {src:only(w,(x,y)=>x<78&&rump(x,y)&&(y<104||y>116||x<=75-Math.max(0,y-109)*1.15)),box:[41,77],foot:61,shift:0}],
      fore:[{src:only(w,(x,y)=>x>=78&&(x<108||chest(x,y))&&(y>=112?x>=83:x>=88)),box:[78,112],foot:95,shift:0},
            {src:only(v,(x,y)=>!(y<112&&v[(y*C+x)*4+2]>110)&&x>=90+Math.max(0,y-108)*1.02&&y>=90&&x<=(y<102?109+(y-90)*.75:y<112?119+(y-100)*.35:136)),box:[88,136],foot:122,shift:2}],
      farHind:[{src:only(w,(x,y)=>x<48&&y>98&&!rump(x-1,y)),box:[20,48],foot:32,shift:0},
            {src:only(v,(x,y)=>x>=47&&x<=71&&y>=112),box:[47,71],foot:59,shift:2,top:118}],
      farFore:[{src:only(v,(x,y)=>x>=78&&x<=100&&y>=113&&!(x>97&&y<120)),box:[78,100],foot:89,shift:5,top:118},
            {src:only(w,(x,y)=>x>=105&&y>=104&&!chest(x,y-1)),box:[105,134],foot:121,shift:0,top:0}]};
  }
  draw(out,gait){
    out.fill(0);this.gait=gait;const all=[-10,-20,C+10,C+4],tall=1,wide=1;
    // Walk: hind and front paw of one side, then of the other.
    const S=26,duty=.6,bob=Math.sin(this.gait*12.566+.6)*1.1,sway=Math.sin(this.gait*6.283)*.012,go=1;
    const foot=o=>{const p=(this.gait+o)%1;if(p<duty)return[(S/2-S*p/duty)*go,0];const u=(p-duty)/(1-duty),k=u-Math.sin(6.283*u)/6.283*.75;return[(-S/2+S*k)*go,7*go*Math.pow(Math.sin(Math.PI*u),1.2)]};
    const place=(x,y)=>{const a=sway,X=(x-72)*wide;return[72+X,GROUND-(GROUND-(y+bob+X*a))*tall]};
    // The drawing nearer to where the paw is, moved the rest of the way.
    const step=(name,middle,o,coat)=>{const[d,up]=foot(o),at=middle+d,k=this.legs[name],a=k[at<(k[0].foot+k[0].shift+k[1].foot+k[1].shift)/2?0:1];leg(out,a.src,a.box,[at-a.foot-a.shift,up],a.top??0,a.shift,coat)};
    step('farHind',48,.5);step('farFore',108,.92);
    const s=this.walkBody;
    const back=(x,y)=>[x,y-bob-(x-72)*sway];
    warp(out,this.rim,[30,90,C,116],back);step('hind',49,0);warp(out,s,all,back);step('fore',109,.42,(x,y)=>{const p=back(x,y);return this.onCoat(p[0],p[1])});
  }
}
for(let n=0;n<64;n++){const o=px();for(let i=0;i<C*C;i++){const k=(n*C*C+i)*4,a=raw[k+3];o[i*4+3]=a;for(let c=0;c<3;c++)o[i*4+c]=raw[k+c]*a/255}cells.push(o)}
const walk=new Walk,out=new Float32Array(W*H*4),all=[];
for(let n=0;n<COUNT;n++){walk.draw(out,n/COUNT);const b=Buffer.alloc(C*C*4);for(let y=0;y<C;y++)for(let x=0;x<C*4;x++)b[y*C*4+x]=clamp(Math.round(out[(y+OY)*W*4+OX*4+x]),0,255);all.push(b)}
fs.writeFileSync(to,Buffer.concat(all));
