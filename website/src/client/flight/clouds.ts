import { Data3DTexture, LinearFilter, LinearMipmapLinearFilter, Matrix4, RepeatWrapping, RGFormat, Vector3 } from "three";
import { light, pass, skyFunctions, skyUniforms } from "./sky";

/** Repeating noise: billows for the body of a cloud and finer ones for its edge. */
function billows(size: number) {
  const data = new Uint8Array(size**3*2);
  let seed = 7;
  const next = () => (seed = (seed*16807)%2147483647)/2147483647;
  const cells = (n: number) => {
    const points = Float32Array.from({length:n**3*3},next);
    return (x: number, y: number, z: number) => {
      const px = x*n, py = y*n, pz = z*n, ix = Math.floor(px), iy = Math.floor(py), iz = Math.floor(pz);
      let best = 9;
      for (let a=-1; a<2; a++) for (let b=-1; b<2; b++) for (let c=-1; c<2; c++) {
        const k = (((ix+a+n)%n)*n*n+((iy+b+n)%n)*n+(iz+c+n)%n)*3;
        const dx = ix+a+points[k]-px, dy = iy+b+points[k+1]-py, dz = iz+c+points[k+2]-pz;
        best = Math.min(best,dx*dx+dy*dy+dz*dz);
      }
      return 1-Math.min(1,Math.sqrt(best));
    };
  };
  const [a,b,c,d] = [4,8,14,24].map(cells);
  for (let i=0,z=0; z<size; z++) for (let y=0; y<size; y++) for (let x=0; x<size; x++,i+=2) {
    const [u,v,w] = [x/size,y/size,z/size], mid = b(u,v,w), fine = c(u,v,w);
    data[i] = 255*(a(u,v,w)*.6+mid*.27+fine*.13);
    data[i+1] = 255*(mid*.45+fine*.33+d(u,v,w)*.22);
  }
  const texture = new Data3DTexture(data,size,size,size);
  texture.format = RGFormat;
  texture.wrapS = texture.wrapT = texture.wrapR = RepeatWrapping;
  texture.minFilter = LinearMipmapLinearFilter; texture.magFilter = LinearFilter; texture.generateMipmaps = true;
  texture.unpackAlignment = 1; texture.needsUpdate = true;
  return texture;
}

export function createClouds() {
  const uniforms = {
    ...skyUniforms, cover: light.cover, billow:{value:billows(64)}, depth:{value:null as unknown}, unproject:{value:new Matrix4()}, eye:{value:new Vector3()}, steps:{value:52},
  };
  return { uniforms, ...pass(/* glsl */`
    precision highp sampler3D;
    varying vec2 at; uniform sampler3D billow; uniform sampler2D depth; uniform mat4 unproject; uniform vec3 eye; uniform float cover, steps;
    ${skyFunctions}
    const float BASE = 2050., TOP = 3500.;
    float density(vec3 p, float far) {
      float h = (p.y-BASE)/(TOP-BASE);
      if (h < 0. || h > 1.) return 0.;
      vec3 q = p+vec3(time*9.,0.,time*3.);
      float field = textureLod(billow,vec3(q.xz/15500.,.37),0.).r*.62+textureLod(billow,vec3(q.zx/5200.,.71),0.).r*.38;
      float here = smoothstep(1.-cover-.02,1.-cover+.24,field);
      if (here <= 0.) return 0.;
      // Flat below, heaped above.
      float body = smoothstep(0.,.07,h)*smoothstep(1.,.18,h/(.25+.75*here));
      float shape = textureLod(billow,q/vec3(2600.,2100.,2600.),0.).r;
      float d = shape-(1.-here*body)*.86;
      if (d <= 0.) return 0.;
      float edge = textureLod(billow,q/520.+vec3(0.,-time*.004,0.),far > 9000. ? 1. : 0.).g;
      return clamp(d*2.6-(1.-edge)*.62*(1.-clamp(d*2.2,0.,1.)),0.,1.);
    }
    void main() {
      vec4 end = unproject*vec4(at*2.-1.,1.,1.); vec3 d = normalize(end.xyz/end.w-eye);
      float z = texture2D(depth,at).r;
      vec4 hit = unproject*vec4(at*2.-1.,z*2.-1.,1.);
      float limit = z >= 1. ? 46000. : distance(hit.xyz/hit.w,eye);
      float enter = d.y > 0. ? (BASE-eye.y)/d.y : (TOP-eye.y)/d.y, leave = d.y > 0. ? (TOP-eye.y)/d.y : (BASE-eye.y)/d.y;
      if (eye.y > BASE && eye.y < TOP) enter = 0.;
      enter = max(enter,0.); leave = min(leave,limit);
      vec3 sum = vec3(0); float seen = 1., where = 0., weight = 0.;
      if (leave > enter && abs(d.y) > .0005) {
        float m = dot(d,sunDirection);
        float phase = mix(.0796*(1.-.64)/pow(1.64-1.6*m,1.5),.0796*(1.-.04)/pow(1.04+.4*m,1.5),.62)*1.15+.03;
        float jitter = fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(.06711056,.00583715))));
        float span = min(leave-enter,30000.), step_, t;
        vec3 above = skyAt(vec3(0.,1.,0.)), around = skyAt(normalize(vec3(d.x,.12,d.z)));
        for (float i=0.; i<steps; i++) {
          // Short steps close by, longer ones far away.
          float now = (i+jitter)/steps; t = enter+span*pow(now,1.7); step_ = span*1.7*pow(now,.7)/steps;
          vec3 p = eye+d*t; float c = density(p,t);
          if (c > .004) {
            float shade = 0., s = 60.;
            for (int j=0; j<5; j++) { shade += density(p+sunDirection*s,t)*s*.62; s *= 1.75; }
            float h = (p.y-BASE)/(TOP-BASE), sigma = .0135;
            float beam = max(exp(-shade*sigma),.32*exp(-shade*sigma*.22))*(1.-.55*exp(-c*22.));
            vec3 glow = sunColor*beam*phase*3.1+mix(around*.75,above*1.5,.35+.5*h)*(.42+.58*h)*.9;
            float gone = exp(-c*sigma*step_*1.25);
            sum += glow*seen*(1.-gone); where += t*seen*(1.-gone); weight += seen*(1.-gone); seen *= gone;
            if (seen < .015) break;
          }
        }
      }
      if (weight > 0.) {
        vec3 clear = sum/weight;
        sum = aerial(clear,eye,eye+d*where/weight)*weight;
      }
      gl_FragColor = vec4(sum,1.-seen < .985 ? 1.-seen : 1.);
    }`,uniforms) };
}
