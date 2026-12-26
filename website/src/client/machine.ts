/**
 * The mark of Lina as a machine: a piece falls into the L, travels through it and rises out of its foot
 * in another shape, until it is the block of the logo again. One fragment shader draws everything from distance functions, so there is no
 * model, texture or film to load.
 */
const fragment = `#version 300 es
precision highp float;
uniform vec2 center;      // the middle of the mark in pixels, from the lower left corner
uniform float unit;       // pixels per unit; the mark is four units wide
uniform mat3 turn;        // turns the mark towards the camera
uniform vec3 lift;
uniform vec4 piece[2];    // place and size
uniform mat3 spin[2];
uniform int shape[2];
uniform float melt[2];    // how far a piece and the L pull on each other
uniform vec4 swallow;     // where the L bulges, and how much
uniform float night;      // 1 on a black page, 0 on a white one
out vec4 color;

const float FLOOR = -2.2;

float box(vec2 p, vec2 size, float corner) {
  vec2 q = abs(p)-size+corner;
  return length(max(q,0.))+min(max(q.x,q.y),0.)-corner;
}
/** A flat shape with some depth and soft edges. */
float slab(float outline, float depth, float corner) {
  vec2 q = vec2(outline,depth)+corner;
  return min(max(q.x,q.y),0.)+length(max(q,0.))-corner;
}
float solid(vec3 p, int kind) {
  if (kind == 0) return length(p)-.8;
  if (kind == 1) return slab(box(p.xy,vec2(.77),.16),abs(p.z)-.77,.14);
  if (kind == 2) {                                    // a prism with three sides
    vec2 q = vec2(abs(p.x)-.66,p.y+.12+.66/1.7320508);
    if (q.x+1.7320508*q.y > 0.) q = vec2(q.x-1.7320508*q.y,-1.7320508*q.x-q.y)/2.;
    q.x -= clamp(q.x,-1.32,0.);
    return slab(-length(q)*sign(q.y)-.2,abs(p.z)-.55,.13);
  }
  if (kind == 3) { p.xy = mat2(.8,.6,-.6,.8)*p.xy; p.y -= clamp(p.y,-.46,.46); return length(p)-.5; }
  if (kind == 4) {                                    // six sides
    const vec3 k = vec3(-.8660254,.5,.5773503);
    vec2 q = abs(p.xy);
    q -= 2.*min(dot(k.xy,q),0.)*k.xy;
    q -= vec2(clamp(q.x,-k.z*.64,k.z*.64),.64);
    return slab(length(q)*sign(q.y)-.14,abs(p.z)-.5,.13);
  }
  return length(vec2(length(p.xy)-.56,p.z))-.28;      // a ring
}
// Distance, and how much of it is a piece and not the L.
vec2 join(vec2 a, vec2 b, float k) {
  float h = max(1.-abs(a.x-b.x)/(4.*k),0.), m = h*h*.5;
  return a.x < b.x ? vec2(a.x-h*h*k,mix(a.y,b.y,m)) : vec2(b.x-h*h*k,mix(b.y,a.y,m));
}
vec2 pieces(vec3 p, vec2 found) {
  for (int i=0; i<2; i++) {
    float size = piece[i].w;
    if (size < .01) continue;
    vec3 q = p-piece[i].xyz;
    float near = length(q)-1.4*size;
    vec2 own = vec2(near > .8 ? near : solid(spin[i]*q/size,shape[i])*size,1);
    found = melt[i] > .001 ? join(found,own,melt[i]) : (own.x < found.x ? own : found);
  }
  return found;
}
vec2 map(vec3 p) {
  float stem = box(p.xy-vec2(-1.0625,-.21875),vec2(.5,1.34375),.17), foot = box(p.xy-vec2(0,-1.03125),vec2(1.5625,.53125),.17);
  // The inner corner is a little round, so that it catches light.
  vec2 corner = p.xy-vec2(-.5625,-.5);
  float round = .16*max(1.-3.*dot(corner,corner),.001), h = max(1.-abs(stem-foot)/round,0.), l = min(stem,foot)-h*h*round*.25;
  vec3 q = p-swallow.xyz;
  l = slab(l,abs(p.z)-.58,.16)-swallow.w*exp(-dot(q,q)*2.4);
  return pieces(p,vec2(l,0));
}
vec3 normal(vec3 p) {
  vec2 e = vec2(1,-1)*.002;
  return normalize(e.xyy*map(p+e.xyy).x+e.yyx*map(p+e.yyx).x+e.yxy*map(p+e.yxy).x+e.xxx*map(p+e.xxx).x);
}
// The studio: a dark room with a few soft lights. They stay where they are when the mark turns.
float panel(vec3 d, vec3 to, vec2 size, float soft) {
  vec3 z = normalize(to), x = normalize(cross(vec3(0,1,.001),z)), y = cross(z,x);
  float t = dot(d,z);
  if (t < .02) return 0.;
  vec2 q = abs(vec2(dot(d,x),dot(d,y))/t)-size;
  return smoothstep(soft,-soft,max(q.x,q.y));
}
float room(vec3 d) {
  float key = panel(d,vec3(-.62,.9,.42),vec2(.62,.3),.2), left = panel(d,vec3(-1.,.05,.3),vec2(.12,1.5),.1);
  float right = panel(d,vec3(1.,.1,.28),vec2(.07,1.6),.05), back = panel(d,vec3(.3,.5,-1.),vec2(1.3,.24),.2);
  float dark = .004+.02*smoothstep(-.2,1.,d.y)+1.5*key+1.6*left+1.7*right+3.*back+.34*panel(d,vec3(-.75,.4,1.),vec2(.45,.9),.55);
  // In a white room, metal needs something dark to show: the horizon, and the space behind the camera.
  float bright = mix(.34,.95,smoothstep(-.3,.9,d.y));
  bright *= 1.-.8*exp(-pow((d.y+.02)/.2,2.))*smoothstep(-.9,.5,d.z);
  bright += .95*panel(d,vec3(-1.15,.72,1.),vec2(.42,.42),.7);
  bright = mix(bright,.62,smoothstep(-.35,-.9,d.y));
  return mix(bright+1.5*key+1.8*left+2.4*right+1.2*back,dark,night);
}
float metal(vec3 n, vec3 view, float mirror) {
  float edge = pow(1.-max(dot(n,view),0.),5.), key = .5+.5*dot(n,normalize(vec3(-.45,.8,.65)));
  // Satin: some of the light spreads, the rest is a mirror.
  return mirror*mix(mix(.72,.62,night),1.,edge)+mix(.16,.42,night)*key*key;
}
// Goes along a ray. Returns the way to what it hits or passes, and how much of a pixel that covers.
vec2 trace(vec3 o, vec3 d, float pixel) {
  // Most rays miss everything.
  float near = 1e3, end = 0.;
  { float b = dot(-o,d), off = length(o+d*b); if (off < 2.3) { near = min(near,b-2.3); end = max(end,b+2.3); } }
  for (int i=0; i<2; i++) if (piece[i].w > .01) {
    float reach = 1.45*piece[i].w, b = dot(piece[i].xyz-o,d);
    if (length(o+d*b-piece[i].xyz) < reach) { near = min(near,b-reach); end = max(end,b+reach); }
  }
  if (end <= 0.) return vec2(0);
  float t = near, close = 1e3, closest = t;
  for (int i=0; i<72 && t < end; i++) {
    float gap = map(o+d*t).x, wide = pixel*t;
    if (gap < wide*close) { close = gap/wide; closest = t; }
    if (gap < wide*.35) return vec2(t,1);
    t += gap*.88;
  }
  return vec2(closest,clamp(1.35-close,0.,1.));     // the rim fades over one pixel
}
float shade(vec3 p, vec3 ray) {
  // Faces are a little rounder for the light than they are, so that it changes across them.
  vec3 own = normal(p), n = normalize(turn*(own+.09*vec3(p.xy,0))), view = -ray, seen = reflect(ray,n), r = seen*turn;
  float metallic = smoothstep(.25,.75,map(p).y), mirror = room(seen), s = .06;
  // Silver mirrors the black L, and the L gets darker next to something. What a ray only just misses
  // fades, which keeps the edges smooth.
  vec2 near = vec2(.026,0);
  for (int i=0; i<28 && s < 5.; i++) {
    float gap = map(p+own*.028+r*s).x;
    if (gap < near.x) near = vec2(gap,s);
    if (gap < .01) break;
    s += max(gap*.92,.012);
  }
  mirror *= mix(mix(mix(.4,1.,smoothstep(0.,1.4,near.y)),.06,metallic),1.,smoothstep(.01,.026,near.x));
  float edge = pow(1.-max(dot(n,view),0.),5.);
  return mix(.0015+mirror*mix(mix(.022,.16,night),1.,edge),metal(n,view,mirror),metallic);
}
/** How much light the mark and its pieces take from the floor below them. */
float shadow(vec3 from, vec3 ray) {
  if (ray.y > -.001) return 0.;
  vec3 p = from+ray*(FLOOR-from.y)/ray.y, q = vec3(p.x-lift.x,0,p.z-lift.z)*turn;
  float open = 1.-.62*smoothstep(1.15,-.35,box(q.xz,vec2(1.45,.5),.3));
  for (int i=0; i<2; i++) {
    vec3 at = turn*piece[i].xyz+lift;
    float size = piece[i].w, up = at.y-FLOOR, wide = .75*size+.2*up;
    open *= 1.-.6*size*size/(wide*wide+.3)*exp(-dot(p.xz-at.xz,p.xz-at.xz)/(wide*wide)-.16*up*up);
  }
  return 1.-open;
}
void main() {
  vec2 at = (gl_FragCoord.xy-center)/unit;
  // The camera is nine units away, and a point in the middle plane keeps its size.
  vec3 from = vec3(0,0,9), ray = normalize(vec3(at,-9.));
  float pixel = 1./unit/9.;
  vec2 found = trace((from-lift)*turn,ray*turn,pixel);     // vector * matrix turns the other way round
  float under = found.y < 1. ? shadow(from,ray)*mix(.5,0.,night) : 0.;
  if (found.y+under <= .002) discard;
  float light = found.y > 0. ? pow(1.-exp(-1.75*shade((from+ray*found.x-lift)*turn,ray)),1./2.2) : 0.;
  // A little noise hides the steps between similar greys.
  float noise = (fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453)-.5)/255.;
  color = vec4(vec3(light+noise)*found.y,found.y+(under+noise)*(1.-found.y));
}`;

type Vector = [number, number, number];
const clamp = (x: number) => Math.min(1,Math.max(0,x));
const mix = (a: number, b: number, t: number) => a+(b-a)*t;
const smooth = (x: number) => (x = clamp(x))*x*(3-2*x);
/** Turns around x, then y, then z, in the column order of WebGL. */
function rotation(x: number, y: number, z: number) {
  const [a,b,c,d,e,f] = [Math.cos(x),Math.sin(x),Math.cos(y),Math.sin(y),Math.cos(z),Math.sin(z)];
  return [f*0+c*e, c*f, -d, b*d*e-a*f, b*d*f+a*e, b*c, a*d*e+b*f, a*d*f-b*e, a*c];
}

const STEM = -1.0625, FOOT = -1.03, REST: Vector = [.6875,.75,0];
// What rests in the L, one after the other: a ball, a prism, a rod, a piece with six sides, a ring and
// the block of the logo. Each piece leaves, falls in again and comes out as the next one.
const BLOCK = 1, shapes = [0,2,3,4,5,BLOCK];
// When a piece reaches the L, is inside, begins to rise, has risen and leaves again, in seconds.
const LAND = .85, INSIDE = 1.12, RISE = 1.5, SETTLE = 2.1, STEP = 2.3;
/** When the last piece has come to rest, and the picture is the logo again. */
export const END = (shapes.length-1)*STEP+SETTLE+1.9;

type Piece = { at: Vector; size: number; spin: number[]; melt: number; shape: number };
const nothing: Piece = { at: [0,0,0], size: 0, spin: rotation(0,0,0), melt: 0, shape: BLOCK };
/** A piece that has just risen swings a little. */
const bob = (since: number) => since > 0 ? .05*Math.sin(since*5)*Math.exp(-since*3)*smooth(since*3) : 0;
function leaving(t: number, shape: number): Piece {
  const go = clamp(t/.8);
  return go === 1 ? nothing : { shape, at: [REST[0]+7.5*go**2.2,REST[1]+bob(t+STEP-SETTLE)+1.1*go**2,1.6*go**2], size: 1, melt: 0,
    spin: rotation(-1.5*go**1.5,2.6*go**1.5,-.8*go**1.5) };
}
function passing(t: number, from: number, to: number): Piece {
  if (t < 0 || t >= INSIDE && t < RISE) return nothing;
  if (t < INSIDE) {
    const fall = Math.min(t/LAND,1), sink = smooth((t-LAND)/(INSIDE-LAND));
    return { shape: from, at: [STEM,mix(mix(9,1.75,fall*fall),.2,sink),0], size: mix(.86,.42,sink), spin: rotation(t*2,t*1.4,0), melt: .16*smooth((t-LAND+.12)/.2) };
  }
  const rise = clamp((t-RISE)/(SETTLE-RISE)), over = 1+2.2*(rise-1)**3+1.2*(rise-1)**2;
  return { shape: to, at: [REST[0],mix(FOOT,REST[1],over)+bob(t-SETTLE),0], size: mix(.42,1,smooth(rise*1.35)),
    spin: rotation(0,(1-smooth(rise))*-1.6,0), melt: .17*(1-smooth((rise-.45)/.3)) };
}
/** The way through the L. */
function inside(t: number): [number, number, number, number] {
  const way = clamp((t-INSIDE+.12)/(RISE-INSIDE+.2)), first = 1.25, second = REST[0]-STEM, gone = way*(first+second);
  const strength = .2*Math.sin(Math.PI*clamp((t-LAND)/(RISE+.25-LAND)));
  return gone < first ? [STEM,.22-gone,0,strength] : [STEM+gone-first,FOOT,0,strength];
}

/** Draws the machine into the canvas, with the middle of the mark over the middle of `anchor`. */
export function machine(canvas: HTMLCanvasElement, anchor: Element) {
  const gl = canvas.getContext("webgl2",{ antialias:false, premultipliedAlpha:true, powerPreference:"low-power" });
  if (!gl) return undefined;
  const program = gl.createProgram();
  for (const [kind,source] of [[gl.VERTEX_SHADER,"#version 300 es\nvoid main(){gl_Position=vec4(vec2(gl_VertexID%2,gl_VertexID/2)*4.-1.,0,1);}"],[gl.FRAGMENT_SHADER,fragment]] as const) {
    const shader = gl.createShader(kind)!;
    gl.shaderSource(shader,source);
    gl.compileShader(shader);
    gl.attachShader(program,shader);
  }
  gl.linkProgram(program);
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  const uniform = (name: string) => gl.getUniformLocation(program,name);
  let at: Record<string, WebGLUniformLocation | null> = {}, linked = false;
  function ready() {
    if (linked) return true;
    if (parallel && !gl!.getProgramParameter(program,parallel.COMPLETION_STATUS_KHR)) return false;
    if (!gl!.getProgramParameter(program,gl!.LINK_STATUS)) throw new Error(gl!.getShaderInfoLog(gl!.getAttachedShaders(program)![1]) || "The machine can’t be drawn");
    gl!.useProgram(program);
    at = Object.fromEntries(["center","unit","turn","lift","piece","spin","shape","melt","swallow","night"].map(name => [name,uniform(name)]));
    return linked = true;
  }

  // `detail` drops on slow graphics chips.
  let detail = Math.min(devicePixelRatio,2), box = { x:0, y:0, unit:1 };
  function measure() {
    const frame = canvas.getBoundingClientRect(), target = anchor.getBoundingClientRect();
    canvas.width = Math.round(frame.width*detail);
    canvas.height = Math.round(frame.height*detail);
    box = { x:(target.left+target.width/2-frame.left)*detail, y:(frame.bottom-target.top-target.height/2)*detail, unit:target.width/4*detail };
  }

  return {
    measure,
    /** Draws the moment `time` with the mark turned by `yaw` and `pitch`, on a black page at `night`. Returns whether it could. */
    draw(time: number, yaw: number, pitch: number, night: boolean) {
      if (!ready()) return false;
      const n = Math.min(Math.max(Math.floor(time/STEP),0),shapes.length-1), t = time-n*STEP, before = shapes.at(n-1)!;
      const pieces = time < END ? [leaving(t,before),passing(t,before,shapes[n])] : [leaving(-STEP,BLOCK),nothing];
      // The L gives way under a piece and swings back, and again when it comes out.
      const swing = (since: number, speed: number) => since > 0 ? Math.exp(-since*5)*Math.sin(since*speed) : 0;
      const bounce = swing(t-LAND,15), kick = swing(t-RISE-.1,14);
      gl.viewport(0,0,canvas.width,canvas.height);
      gl.clearColor(0,0,0,0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.uniform2f(at.center,box.x,box.y);
      gl.uniform1f(at.unit,box.unit);
      gl.uniformMatrix3fv(at.turn,false,rotation(pitch+bounce*.03,yaw,Math.PI/18+bounce*.035-kick*.02));
      gl.uniform3f(at.lift,0,-bounce*.1-kick*.05,0);
      gl.uniform4fv(at.piece,pieces.flatMap(({at:p,size}) => [...p,size]));
      gl.uniformMatrix3fv(at.spin,true,pieces.flatMap(item => item.spin));
      gl.uniform1iv(at.shape,pieces.map(item => item.shape));
      gl.uniform1fv(at.melt,pieces.map(item => item.melt));
      gl.uniform4fv(at.swallow,inside(t));
      gl.uniform1f(at.night,Number(night));
      gl.drawArrays(gl.TRIANGLES,0,3);
      return true;
    },
    /** Uses fewer pixels. */
    coarser() { if (detail > .75) { detail *= .8; measure(); } },
  };
}
