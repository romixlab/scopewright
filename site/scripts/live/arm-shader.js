// The robot arm as a distance field, drawn on the graphics card.
const GLSL_ARM = `
#version 300 es
precision highp float;out vec4 o;uniform vec2 R,Cn;uniform float Zm;
uniform vec3 Eye,Fx,Fy,Fz,S,E,W,T,N,E2,W2,T2,bg,floorC,body,dark,rim;uniform float gh,lit;
float bx(vec3 p,vec3 b,float r){vec3 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.)-r;}
float cy(vec3 p,vec3 c,vec3 a,float h,float r){p-=c;float y=dot(p,a);vec2 d=vec2(length(p-a*y)-r,abs(y)-h)+.03;
return min(max(d.x,d.y),0.)+length(max(d,0.))-.03;}
float seg(vec3 p,vec3 a,vec3 b,vec3 sz){vec3 u=b-a;float l=length(u);u/=l;vec3 v=cross(N,u),q=p-(a+b)*.5;
vec3 z=vec3(dot(q,u),dot(q,v),dot(q,N));float k=mix(1.15,.8,clamp(z.x/l+.5,0.,1.));
return bx(vec3(z.x,z.y/k,z.z/k),vec3(l*.5,sz.yz),.05)*.85;}
vec2 mn(vec2 a,vec2 b){return a.x<b.x?a:b;}
float fore(vec3 p,vec3 e,vec3 w,vec3 t){float d=seg(p,e,w,vec3(0,.1,.1));d=min(d,cy(p,e,N,.2,.17));
vec3 u=normalize(t-w);d=min(d,cy(p,w,u,.07,.12));vec3 q=p-w-u*.24;
q=vec3(dot(q,u),dot(q,cross(N,u)),abs(dot(q,N))-.085);return min(d,bx(q,vec3(.16,.05,.025),.015));}
vec2 map(vec3 p){vec2 d=vec2(cy(p,vec3(0,.09,0),vec3(0,1,0),.09,.46),1.);
d=mn(d,vec2(cy(p,vec3(0,.34,0),vec3(0,1,0),.2,.27),0.));d=mn(d,vec2(cy(p,S,N,.25,.23),1.));
d=mn(d,vec2(seg(p,S,E,vec3(0,.14,.12)),0.));
float f=seg(p,E,W,vec3(0,.1,.1));d=mn(d,vec2(f,0.));d=mn(d,vec2(cy(p,E,N,.2,.17),1.));vec3 u=normalize(T-W);
d=mn(d,vec2(cy(p,W,u,.07,.12),1.));vec3 q=p-W-u*.24;q=vec3(dot(q,u),dot(q,cross(N,u)),abs(dot(q,N))-.085);
return mn(d,vec2(bx(q,vec3(.16,.05,.025),.015),1.));}
vec3 nrm(vec3 p){vec2 e=vec2(.002,-.002);
return normalize(e.xyy*map(p+e.xyy).x+e.yyx*map(p+e.yyx).x+e.yxy*map(p+e.yxy).x+e.xxx*map(p+e.xxx).x);}
float sh(vec3 p,vec3 l){float r=1.,t=.04;for(int i=0;i<22;i++){float h=map(p+l*t).x;r=min(r,9.*h/t);
t+=clamp(h,.04,.3);if(r<.01||t>4.)break;}return clamp(r,0.,1.);}
void main(){vec2 uv=(gl_FragCoord.xy-Cn)/Zm;vec3 rd=normalize(Fx*uv.x+Fy*uv.y+Fz*2.6),ro=Eye;
vec3 L=normalize(vec3(-.5,1.,.55));
float t=2.,m=-1.;float b=dot(ro-vec3(0,1.1,0),rd),cc=dot(ro-vec3(0,1.1,0),ro-vec3(0,1.1,0))-6.2,ds=b*b-cc;
float tf=rd.y<0.?-ro.y/rd.y:1e9;
if(ds>0.){t=max(0.,-b-sqrt(ds));float te=min(-b+sqrt(ds),tf);for(int i=0;i<80;i++){vec2 h=map(ro+rd*t);
if(h.x<.0015*t*.4){m=h.y;break;}t+=h.x;if(t>te)break;}}
vec3 c=bg;
if(m>-.5){vec3 p=ro+rd*t,n=nrm(p);
float df=max(dot(n,L),0.)*sh(p+n*.01,L),sk=.5+.5*n.y,ao=clamp(map(p+n*.14).x/.14,0.,1.);vec3 al=m<.5?body:dark;
c=al*(df*1.05+sk*mix(.28,.5,lit)*mix(.45,1.,ao)+.06);float sp=pow(max(dot(reflect(-L,n),-rd),0.),m<.5?28.:60.);
c+=sp*.28*step(.01,df);c+=pow(1.-max(dot(n,-rd),0.),4.)*.22*mix(body,vec3(1),.5)*(1.-lit*.7);}
else if(tf<60.){vec3 p=ro+rd*tf;float r=length(p.xz),fd=exp(-r*r*.055);
vec2 g=abs(fract(p.xz*2.-.5)-.5)/fwidth(p.xz*2.);float ln=1.-min(min(g.x,g.y),1.);
float s=r<4.?sh(p+vec3(0,.004,0),L):1.;c=mix(bg,floorC,fd*.35);c=mix(c,floorC,ln*fd*.8);
c*=mix(1.,mix(.35,.62,lit),(1.-s)*smoothstep(4.,2.,r));t=tf;}
if(gh>.01&&ds>0.){float q=max(0.,-b-sqrt(ds)),mi=1e9,in0=0.;float te=-b+sqrt(ds);for(int i=0;i<64;
i++){float h=fore(ro+rd*q,E2,W2,T2);mi=min(mi,h/q);if(h<.002){in0=1.;break;}q+=h;if(q>te)break;}
float px=1./(Zm*2.6);float ed=in0>.5?0.:smoothstep(2.6*px,1.2*px,mi);vec3 gc=rim;if(in0>.5){vec3 p=ro+rd*q;
vec2 e=vec2(.003,-.003);
vec3 n=normalize(e.xyy*fore(p+e.xyy,E2,W2,T2)+e.yyx*fore(p+e.yyx,E2,W2,T2)+e.yxy*fore(p+e.yxy,E2,W2,
T2)+e.xxx*fore(p+e.xxx,E2,W2,T2));ed=.13+.75*pow(1.-max(dot(n,-rd),0.),2.2);if(q>t+.02)ed*=.35;}c=mix(c,gc,ed*gh);}
o=vec4(pow(clamp(c,0.,1.),vec3(.4545)),1);}
`;
