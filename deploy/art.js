// Adapted from Paper Shaders' Dithering, Apache-2.0. Replace the sphere
// distance function with two linked rings. See docs/paper/{LICENSE,NOTICE}.
import { ShaderMount, ditheringFragmentShader } from '@paper-design/shaders';
const holder=document.querySelector('#art'), control=document.querySelector('#motion');
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
let moving=!reduced.matches, mount;
const linked = ditheringFragmentShader.replace(/\/\/ Sphere[^]*?shape \*= step\(0\., d\);/, `
    vec2 p = shapeUV * 1.25;
    float tilt = .32 + .115*sin(t*1.35);
    p = mat2(cos(tilt),-sin(tilt),sin(tilt),cos(tilt))*p;
    float z = .57;
    float a = .84 + .18*sin(1.7*t);
    float c=cos(a), s=sin(a);
    vec3 n=vec3(0.);
    for(int i=0;i<34;i++){
      float stepSize=2.;
      for(int j=0;j<2;j++){
        float side = j==0 ? 1. : -1.;
        vec3 q = vec3(p.x+.265*side, c*p.y+s*side*z, -s*side*p.y+c*z);
        vec2 delta = vec2(length(q.xy)-.39,q.z);
        float d = length(delta)-.133;
        if(d<stepSize){
          stepSize=d;
          vec3 local=normalize(vec3(normalize(q.xy)*delta.x,delta.y));
          n=vec3(local.x,c*local.y-s*side*local.z,s*side*local.y+c*local.z);
        }
      }
      if(stepSize<.0008){
        float light=dot(n,normalize(vec3(-.6,.9+.2*sin(t),.55)));
        shape=clamp(.72-.56*light+.10*sin(p.x*6.+t*2.)-.08*n.z,.08,1.);
        break;
      }
      z-=stepSize;
      if(z<-.57)break;
    }`);
function update(){
  mount?.setSpeed(moving ? .58 : 0);
  control.textContent=moving?'Ⅱ':'▶';
  control.setAttribute('aria-label',moving?'Pause animation':'Play animation');
}
try{
 if(linked===ditheringFragmentShader)throw Error('Paper shader changed');
 mount=new ShaderMount(holder,linked,{
 u_colorBack:[0,0,0,0],u_colorFront:[.13,.26,.95,1],u_shape:7,u_type:4,u_pxSize:1.75,
 u_scale:1,u_fit:1,u_originX:.5,u_originY:.5,u_worldWidth:0,u_worldHeight:0,
 u_offsetX:0,u_offsetY:0,u_rotation:0
 },undefined,0,0,1,420000);
 if(holder.querySelector('canvas')?.getContext('webgl2')?.getParameter(0x8B8D)){
    holder.classList.add('rendered');control.hidden=false;
    control.onclick=()=>{moving=!moving;update()};
    reduced.onchange=()=>{moving=!reduced.matches;update()};update();
 }
}catch{mount?.dispose()}
