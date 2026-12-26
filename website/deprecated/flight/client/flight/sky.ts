import {
  Color, DataUtils, HalfFloatType, LinearFilter, MathUtils, Mesh, OrthographicCamera, PlaneGeometry, RepeatWrapping, ShaderMaterial, Vector3, WebGLRenderTarget,
  type WebGLRenderer,
} from "three";

/**
 * Light over the lake. The azimuth is a compass bearing. At night the moon takes
 * the place of the sun, so `power` drops and `exposure` rises.
 */
const hours = {
  morning: { azimuth:128, elevation:31, power:20, exposure:.4, haze:1, night:0, cover:.5 },
  noon: { azimuth:172, elevation:46, power:20, exposure:.36, haze:.9, night:0, cover:.52 },
  afternoon: { azimuth:236, elevation:21, power:20, exposure:.42, haze:1.5, night:0, cover:.52 },
  sunset: { azimuth:243, elevation:4.6, power:22, exposure:.74, haze:2.1, night:.2, cover:.5 },
  dusk: { azimuth:246, elevation:.6, power:18, exposure:1.05, haze:1.3, night:.8, cover:.46 },
  night: { azimuth:238, elevation:30, power:.5, exposure:6, haze:.8, night:1, cover:.44 },
  moonset: { azimuth:226, elevation:15, power:.5, exposure:6, haze:1.3, night:1, cover:.48 },
} as const;
export type Hour = keyof typeof hours;

/** The lake runs from 61° (+x) to 241° (−x), and +z points south-east. */
const alongLake = 61;

export const light = {
  sunDirection: { value: new Vector3(0,1,0) },
  sunColor: { value: new Color() },
  power: { value: 20 },
  haze: { value: 1 },
  night: { value: 0 },
  cover: { value: .5 },
  time: { value: 0 },
  sky: { value: null as WebGLRenderTarget["texture"] | null },
  exposure: 1,
};

export function setHour(from: Hour, to: Hour, mix: number) {
  const a = hours[from], b = hours[to], blend = (key: keyof typeof a) => MathUtils.lerp(a[key],b[key],mix);
  const turn = MathUtils.degToRad(blend("azimuth")-alongLake), rise = MathUtils.degToRad(blend("elevation"));
  light.sunDirection.value.set(Math.cos(turn)*Math.cos(rise),Math.sin(rise),Math.sin(turn)*Math.cos(rise));
  // Power and exposure span several stops, so they mix by ratio to keep the picture evenly bright.
  const ratio = (key: "power"|"exposure") => a[key]*(b[key]/a[key])**mix;
  light.power.value = ratio("power");
  light.haze.value = blend("haze");
  light.night.value = blend("night");
  light.cover.value = blend("cover");
  light.exposure = ratio("exposure");
  sunlight();
}

// Scattering per kilometre at sea level, and the height at which it has dropped to 1/e.
const rayleigh = [.0058,.01356,.0331], mie = .004, ozone = [.00065,.00188,.000085];

/** The color of direct sunlight after its way through the air. */
function sunlight() {
  const up = light.sunDirection.value.y, earth = 6361.5;
  const reach = -earth*up+Math.sqrt(Math.max(0,(earth*up)**2+6460**2-earth**2));
  let r = 0, m = 0, o = 0;
  const steps = 32;
  for (let i=0; i<steps; i++) {
    const t = ((i+.5)/steps)**2*reach, dt = reach*(2*i+1)/steps**2;
    const height = Math.sqrt(earth*earth+t*t+2*earth*t*up)-6360;
    r += Math.exp(-height/8)*dt; m += Math.exp(-height/1.2)*dt; o += Math.max(0,1-Math.abs(height-25)/15)*dt;
  }
  const [red,green,blue] = [0,1,2].map(i => light.power.value*Math.exp(-(rayleigh[i]*r+mie*1.1*light.haze.value*m+ozone[i]*o)));
  const n = light.night.value;
  // Moonlight looks blue to the eye.
  light.sunColor.value.setRGB(red*(1-.38*(n > .8 ? (n-.8)*5 : 0)),green*(1-.16*(n > .8 ? (n-.8)*5 : 0)),blue);
}

export const skyFunctions = /* glsl */`
uniform sampler2D sky;
uniform vec3 sunDirection, sunColor;
uniform float haze, night, time;
const vec3 RAYLEIGH = vec3(.0058,.01356,.0331);
vec2 skyUv(vec3 d) {
  float e = asin(clamp(d.y,-1.,1.))/1.5707963;
  return vec2(atan(d.z,d.x)/6.2831853+.5, .5+.5*sign(e)*sqrt(abs(e)));
}
vec3 skyAt(vec3 d) { return texture2D(sky,skyUv(d)).rgb; }
/** Diffuse light from the sky on a surface that faces n. */
vec3 skyLight(vec3 n) {
  vec3 side = normalize(vec3(n.x,.35,n.z)+vec3(1e-4,0,0));
  vec3 c = 1.45*mix(skyAt(side),skyAt(normalize(vec3(n.x*.4,1.,n.z*.4))),.4+.35*max(n.y,0.));
  // Clouds and sunlit slopes take the blue edge off the shadows.
  return mix(c,vec3(dot(c,vec3(.3,.5,.2))),.42);
}
/** Air between the camera and a point; positions in metres. */
vec3 aerial(vec3 color, vec3 eye, vec3 point) {
  vec3 ray = point-eye;
  float far = length(ray), low = min(eye.y,point.y), high = max(max(eye.y,point.y),low+1.), rise = high-low;
  float thin = 8000.*(exp(-low/8000.)-exp(-high/8000.))/rise, wet = 1100.*(exp(-low/1100.)-exp(-high/1100.))/rise;
  vec3 through = exp(-(RAYLEIGH*thin*1.25+.021*haze*wet)*far*.001);
  vec3 d = ray/far;
  vec3 air = skyAt(normalize(vec3(d.x,max(d.y,.02)+.03,d.z)));
  return color*through+air*(1.-through);
}
float hash(vec2 p) { p = fract(p*vec2(123.34,456.21)); p += dot(p,p+45.32); return fract(p.x*p.y); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);
}
`;

export const skyUniforms = {
  sky: light.sky, sunDirection: light.sunDirection, sunColor: light.sunColor, haze: light.haze, night: light.night, time: light.time,
};

const flat = new OrthographicCamera(-1,1,1,-1,0,1);
const sheet = new PlaneGeometry(2,2);
/** A shader that fills a whole render target. */
export function pass(fragmentShader: string, uniforms: ShaderMaterial["uniforms"], options: Partial<ShaderMaterial> = {}) {
  const material = new ShaderMaterial({
    uniforms, fragmentShader, depthTest:false, depthWrite:false, toneMapped:false, ...options,
    vertexShader: "varying vec2 at; void main() { at = uv; gl_Position = vec4(position.xy,0.,1.); }",
  });
  const quad = new Mesh(sheet,material);
  quad.frustumCulled = false;
  return { material, draw(renderer: WebGLRenderer, target: WebGLRenderTarget | null) {
    renderer.setRenderTarget(target);
    renderer.render(quad,flat);
  } };
}

/** Single scattering in a round atmosphere, stored for every direction. */
export function createSky(renderer: WebGLRenderer) {
  const target = new WebGLRenderTarget(256,160,{type:HalfFloatType,depthBuffer:false,wrapS:RepeatWrapping,minFilter:LinearFilter,magFilter:LinearFilter});
  light.sky.value = target.texture;
  const table = pass(/* glsl */`
    varying vec2 at;
    uniform vec3 sunDirection; uniform float power, haze, night;
    const vec3 R = vec3(.0058,.01356,.0331), O = vec3(.00065,.00188,.000085);
    const float GROUND = 6360., TOP = 6460.;
    float leave(vec3 p, vec3 d, float r) { float b = dot(p,d), c = dot(p,p)-r*r; return -b+sqrt(max(b*b-c,0.)); }
    vec3 matter(float h) { return vec3(exp(-h/8.),exp(-h/1.2),max(0.,1.-abs(h-25.)/15.)); }
    vec3 lost(vec3 m) { return exp(-(R*m.x+.0044*haze*m.y+O*m.z)); }
    void main() {
      float e = at.y*2.-1.; e = sign(e)*e*e*1.5707963;
      float a = (at.x-.5)*6.2831853;
      vec3 d = vec3(cos(a)*cos(e),sin(e),sin(a)*cos(e)), p = vec3(0.,GROUND+1.5,0.);
      float b = dot(p,d), c = dot(p,p)-GROUND*GROUND, hit = b*b-c;
      float end = (b < 0. && hit > 0.) ? -b-sqrt(hit) : leave(p,d,TOP);
      float m = dot(d,sunDirection);
      float phaseR = .0597*(1.+m*m), g = .78, phaseM = .1194*(1.-g*g)*(1.+m*m)/((2.+g*g)*pow(1.+g*g-2.*g*m,1.5));
      vec3 sum = vec3(0), done = vec3(0); float before = 0.;
      for (int i=0; i<28; i++) {
        float f = float(i+1)/28., t = f*f*end, dt = t-before; vec3 q = p+d*(before+dt*.5); before = t;
        float h = max(length(q)-GROUND,0.);
        vec3 here = matter(h)*dt; done += here;
        float out_ = leave(q,sunDirection,TOP), last = 0.; vec3 way = vec3(0);
        for (int j=0; j<8; j++) {
          float k = float(j+1)/8., s = k*k*out_, ds = s-last; float y = length(q+sunDirection*(last+ds*.5))-GROUND; last = s;
          way += matter(max(y,-2.))*ds;
        }
        vec3 seen = lost(done);
        sum += seen*lost(way)*(R*here.x*phaseR+.004*haze*here.y*phaseM);
        // Light that has been scattered more than once fills the shadows of the air.
        sum += seen*(R*here.x+.004*haze*here.y)*lost(way*.42)*.034;
      }
      vec3 color = sum*power;
      float moon = max(0.,night-.8)*5.;
      color = color*mix(vec3(1),vec3(.62,.84,1.05),moon)+vec3(.0016,.0028,.0058)*moon*.55;
      gl_FragColor = vec4(color,1.);
    }`,{sunDirection:light.sunDirection,power:light.power,haze:light.haze,night:light.night});
  let last = "";
  return { update() {
    const key = [...light.sunDirection.value.toArray(),light.power.value,light.haze.value].map(v => v.toFixed(4)).join();
    if (key === last) return false;
    last = key;
    table.draw(renderer,target);
    return true;
  } };
}

export const half = DataUtils.toHalfFloat;
