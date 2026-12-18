// Adapted from Paper Shaders' Dithering, Apache-2.0. Replace the sphere
// distance function with the two planes of the Collab mark. See docs/paper/{LICENSE,NOTICE}.
import { ShaderMount, ditheringFragmentShader } from '@paper-design/shaders';
const holder=document.querySelector('#art'), control=document.querySelector('#motion');
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
let moving=!reduced.matches, mount;
const mark = ditheringFragmentShader.replace(/\/\/ Sphere[^]*?shape \*= step\(0\., d\);/, `
    // Coordinates follow mark.svg about its midpoint. Each plane is 22
    // units high at the root and narrows above the step in its leading edge.
    vec2 p = shapeUV * 115.;
    float yaw = .37 + .15*sin(t*1.6);
    float pitch = .095*cos(t*1.4);
    vec2 depth = 46. * vec2(sin(yaw), pitch);
    p.x /= cos(yaw);
    for(int i=0;i<=24;i++) {
      float z = float(i)/24.;
      vec2 q = p + (.5-z) * depth;
      float y = abs(q.y) - 4.5 - 1.15*(1.-cos(1.8*t));
      float x = q.x-y;
      if(y < 0. || y > 44. || x > 4. || x < -48.+20.*step(22.,y)) continue;
      float sweep = .5+.5*cos(.081*q.x+.048*q.y-2.6*t);
      float face = .44+.53*sweep;
      float side = .85+.15*cos(3.14*z);
      if(y>42. || (y>20.&&y<22.&&x< -27.)) side=.31+.23*z;
      shape = i==0 ? face : side;
      break;
    }`);
function update(){
  mount?.setSpeed(moving ? .58 : 0);
  control.textContent=moving?'Ⅱ':'▶';
  control.setAttribute('aria-label',moving?'Pause animation':'Play animation');
}
try{
 if(mark===ditheringFragmentShader)throw Error('Paper shader changed');
 mount=new ShaderMount(holder,mark,{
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
