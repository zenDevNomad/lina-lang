import {
  AdditiveBlending, BufferAttribute, BufferGeometry, ClampToEdgeWrapping, DataTexture, HalfFloatType, LinearFilter, LinearMipmapLinearFilter, Mesh, PlaneGeometry, Points,
  RedFormat, RGBAFormat, ShaderMaterial, SRGBColorSpace, TextureLoader, Vector2, WebGLRenderTarget, type Texture, type WebGLRenderer,
} from "three";
import farPhoto from "../../assets/valley/far.webp?url";
import farRelief from "../../assets/valley/far.relief?url";
import homesFile from "../../assets/valley/homes.bin?url";
import nearPhoto from "../../assets/valley/near.webp?url";
import nearRelief from "../../assets/valley/near.relief?url";
import { half, light, pass, skyFunctions, skyUniforms } from "./sky";

/** Heights are stored above this level so that half floats stay exact enough. */
const LEVEL = 560;
const near = { width:20480, depth:10240, columns:2048, rows:1024 }, far = { width:51200, depth:51200, columns:1536, rows:1536 };
type Area = typeof near;

/** Undo the packing of scene/valley.py: a plane predictor, low bytes, high bytes, gzip. */
async function relief(url: string, { width, depth, columns, rows }: Area) {
  const response = await fetch(url);
  // Some servers already unpack the file because they recognize gzip.
  const packed = new Uint8Array(await response.arrayBuffer());
  const bytes = packed[0] === 0x1f && packed[1] === 0x8b
    ? new Uint8Array(await new Response(new Blob([packed]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()) : packed;
  const count = columns*rows, heights = new Int32Array(count);
  for (let i=0,y=0; y<rows; y++) for (let x=0; x<columns; x++,i++) {
    const code = bytes[i]+bytes[i+count]*256;
    const guess = y && x ? heights[i-columns]+heights[i-1]-heights[i-columns-1] : x ? heights[i-1] : y ? heights[i-columns] : 0;
    heights[i] = guess+(code & 1 ? -(code+1)/2 : code/2);
  }
  const lifted = new Uint16Array(count), normals = new Uint8Array(count*4), cell = 2*width/columns;
  for (let i=0,y=0; y<rows; y++) for (let x=0; x<columns; x++,i++) {
    lifted[i] = half(heights[i]-LEVEL);
    const l = x ? i-1 : i, r = x < columns-1 ? i+1 : i, u = y ? i-columns : i, d = y < rows-1 ? i+columns : i;
    const nx = (heights[l]-heights[r])/cell, nz = (heights[u]-heights[d])/cell, size = Math.hypot(nx,1,nz);
    normals[i*4] = 127.5+127.5*nx/size; normals[i*4+1] = 127.5+127.5/size; normals[i*4+2] = 127.5+127.5*nz/size; normals[i*4+3] = 255;
  }
  const height = new DataTexture(lifted,columns,rows,RedFormat,HalfFloatType);
  height.minFilter = height.magFilter = LinearFilter;
  const normal = new DataTexture(normals,columns,rows,RGBAFormat);
  normal.minFilter = LinearMipmapLinearFilter; normal.magFilter = LinearFilter; normal.generateMipmaps = true; normal.anisotropy = 4;
  height.needsUpdate = normal.needsUpdate = true;
  return { height, normal, size: new Vector2(width,depth), heights: Int16Array.from(heights) };
}

export const reliefFunctions = /* glsl */`
uniform sampler2D nearHeight, farHeight;
bool isNear(vec2 p) { return abs(p.x) < 10200. && abs(p.y) < 5080.; }
float relief(vec2 p) {
  return ${LEVEL}.+(isNear(p) ? textureLod(nearHeight,p/vec2(${near.width}.,${near.depth}.)+.5,0.).r : textureLod(farHeight,p/${far.width}.+.5,0.).r);
}
`;

export async function createValley(renderer: WebGLRenderer, rich: boolean) {
  const loader = new TextureLoader();
  const photo = async (url: string) => {
    const texture = await loader.loadAsync(url);
    texture.colorSpace = SRGBColorSpace; texture.flipY = false; texture.premultiplyAlpha = false; texture.anisotropy = rich ? 12 : 4;
    texture.wrapS = texture.wrapT = ClampToEdgeWrapping;
    return texture;
  };
  const [a,b,nearColor,farColor,homes] = await Promise.all([
    relief(nearRelief,near), relief(farRelief,far), photo(nearPhoto), photo(farPhoto),
    fetch(homesFile).then(file => file.arrayBuffer()).then(data => new Int16Array(data)),
  ]);
  const heights = { nearHeight:{value:a.height}, farHeight:{value:b.height} };

  /** Sunlight (red) and open sky (green) for every point of an area. */
  const shade = ({ width, depth, columns, rows }: Area) => {
    const target = new WebGLRenderTarget(1024,1024*rows/columns,{depthBuffer:false,minFilter:LinearFilter,magFilter:LinearFilter});
    const cast = pass(/* glsl */`
      varying vec2 at; uniform vec3 sunDirection; uniform vec2 size;
      ${reliefFunctions}
      void main() {
        vec2 p = (at-.5)*size; float ground = relief(p)+6., lit = 1., cell = size.x/1024.;
        vec3 d = sunDirection/max(length(sunDirection.xz),.05);
        float t = cell*.8;
        for (int i=0; i<60; i++) {
          float gap = ground+d.y*t-relief(p+d.xz*t);
          lit = min(lit,.5+gap/(t*.035+6.));
          t += max(cell*.7,t*.075);
          if (lit < 0. || t > 26000.) break;
        }
        float open = 0.;
        for (int i=0; i<8; i++) {
          float turn = float(i)*.7854+.3, top = 0.;
          for (int j=1; j<6; j++) { float s = cell*float(j*j)*1.6; top = max(top,(relief(p+s*vec2(cos(turn),sin(turn)))-ground)/s); }
          open += 1.-top/sqrt(1.+top*top);
        }
        gl_FragColor = vec4(clamp(lit,0.,1.),open/8.,0.,1.);
      }`,{...heights,sunDirection:light.sunDirection,size:{value:new Vector2(width,depth)}});
    return { texture: target.texture, draw: () => cast.draw(renderer,target) };
  };
  const shades = [shade(near),shade(far)];
  let stale: typeof shades = [], shaded = false;

  const ground = (part: typeof a, color: Texture, shadow: Texture, distant: boolean) => {
    const material = new ShaderMaterial({
      uniforms: { ...skyUniforms,...heights, photo:{value:color}, normals:{value:part.normal}, shadow:{value:shadow}, size:{value:part.size} },
      defines: distant ? {DISTANT:1} : {},
      toneMapped: false,
      vertexShader: /* glsl */`
        varying vec3 world; uniform vec2 size;
        ${reliefFunctions}
        void main() {
          vec2 p = position.xy*size;
          world = vec3(p.x,relief(p),p.y);
          #ifdef DISTANT
            // Keep the coarse relief below the fine one where they overlap.
            world.y -= 60.*(1.-smoothstep(-250.,0.,max(abs(p.x)-10200.,abs(p.y)-5080.)));
          #endif
          gl_Position = projectionMatrix*viewMatrix*vec4(world,1.);
        }`,
      fragmentShader: /* glsl */`
        varying vec3 world; uniform vec2 size; uniform sampler2D photo, normals, shadow;
        ${skyFunctions}
        ${reliefFunctions}
        vec2 swell(vec2 p, float t) {
          return vec2(noise(p+vec2(t,0.))-noise(p+vec2(.7-t,.3)),noise(p.yx+vec2(3.,t))-noise(p.yx+vec2(3.4,.7+t)));
        }
        void main() {
          vec2 at = world.xz/size+.5;
          #ifdef DISTANT
            if (max(abs(world.x)-10180.,abs(world.z)-5060.) < 0.) discard;
          #endif
          vec4 photoColor = texture2D(photo,at);
          vec3 color = photoColor.rgb, n = normalize(texture2D(normals,at).rgb*2.-1.);
          vec2 visible = texture2D(shadow,at).rg;
          vec3 ray = world-cameraPosition; float dist = length(ray); vec3 eye = ray/dist;
          float water = smoothstep(.9,.62,photoColor.a);
          vec3 result;
          if (water < 1.) {
            // Tree crowns and grass, finer than the photo.
            float grain = dist*.0011, close = 1.-smoothstep(.6,7.,grain);
            float wood = smoothstep(.16,.05,dot(color,vec3(.33)))*smoothstep(-.01,.03,color.g-color.r);
            if (close > 0.) {
              vec2 p = world.xz/7.; float h = noise(p)+.5*noise(p*2.3);
              vec2 slope = vec2(noise(p+vec2(.35,0.))+.5*noise(p*2.3+vec2(.8,0.))-h,noise(p+vec2(0.,.35))+.5*noise(p*2.3+vec2(0.,.8))-h);
              n = normalize(n-vec3(slope.x,0.,slope.y)*(.35+1.7*wood)*close);
              color *= 1.+(h-.75)*(.3+.65*wood)*close;
            }
            float steep = smoothstep(.86,.6,n.y), crag = noise(world.xz/95.+world.y/60.)+.5*noise(world.xz/38.-world.y/31.);
            n = normalize(n+vec3(noise(world.xz/120.)-.5,0.,noise(world.zx/120.+9.)-.5)*(.25+.5*steep)*smoothstep(3000.,9000.,dist));
            color *= 1.+(crag-.75)*.42*steep;
            float patches = noise(world.xz/260.)*.6+noise(world.xz/70.)*.4;
            float snow = smoothstep(2350.,2850.,world.y+patches*620.-300.)*smoothstep(.5,.74,n.y+patches*.12);
            color = mix(color*color*1.5+color*.42,vec3(.8,.84,.9),snow);
            float direct = max(dot(n,sunDirection),0.)*visible.r;
            float open = visible.g*visible.g;
            result = color*(sunColor*direct*.318+skyLight(n)*open+sunColor*.012*(1.-visible.g)*max(sunDirection.y,0.));
          }
          if (water > 0.) {
            float t = time*.35, calm = 1./(1.+dist*.00035);
            vec2 w = swell(world.xz/9.,t)*.5+swell(world.xz/31.,t*.6)*.35+swell(world.xz/3.1,t*1.7)*.3*calm;
            float breeze = .35+.9*noise(world.xz/vec2(900.,420.)+time*.004);
            vec3 up = normalize(vec3(w.x*.085*breeze,1.,w.y*.085*breeze));
            vec3 to = reflect(eye,up); to.y = abs(to.y)+.004; to = normalize(to);
            float fresnel = .02+.98*pow(1.-max(dot(-eye,up),0.),5.);
            // Follow the reflected ray until it meets a mountain.
            vec3 mirror = skyAt(to); float s = 40.;
            for (int i=0; i<26; i++) {
              vec3 q = world+to*s; float gap = q.y-relief(q.xz);
              if (gap < 0.) {
                vec2 u = q.xz/size+.5;
                vec3 c = pow(max(textureLod(photo,u,3.5).rgb,0.),vec3(1.)), m = normalize(textureLod(normals,u,2.).rgb*2.-1.); vec2 v = textureLod(shadow,u,0.).rg;
                mirror = aerial(c*(sunColor*max(dot(m,sunDirection),0.)*v.r*.318+skyLight(m)*v.g*v.g),world,q); break;
              }
              s += max(35.,gap*.75);
              if (s > 14000.) break;
            }
            vec3 deep = pow(color,vec3(1.1))*vec3(.3,.74,.78);
            vec3 body = deep*(sunColor*max(sunDirection.y,0.)*visible.r*.3+skyLight(vec3(0,1,0))*.9);
            vec3 h = normalize(sunDirection-eye); float rough = .012+.02*(1.-calm), d = max(dot(up,h),.05);
            float glint = exp((d*d-1.)/(rough*d*d))/(3.14*rough*d*d*d*d);
            vec3 sea = mix(body,mirror,fresnel)+sunColor*glint*visible.r*fresnel*.09;
            result = water < 1. ? mix(result,sea,water) : sea;
          }
          gl_FragColor = vec4(aerial(result,cameraPosition,world),1.);
        }`,
    });
    const mesh = new Mesh(new PlaneGeometry(1,1,...(distant ? [rich ? 512 : 300,rich ? 512 : 300] : [rich ? 640 : 512,rich ? 320 : 256]) as [number,number]),material);
    // PlaneGeometry faces +z; its y grows with the world's z here, which turns the winding around.
    mesh.geometry.scale(1,-1,1);
    mesh.frustumCulled = false;
    return mesh;
  };

  // A lamp for every house around the lake.
  const lamps = new BufferGeometry(), count = homes.length/2;
  const spots = new Float32Array(count*3);
  for (let i=0; i<count; i++) spots.set([homes[i*2],homes[i*2+1],(i*.61803)%1],i*3);
  lamps.setAttribute("position",new BufferAttribute(spots,3));
  const windows = new Points(lamps,new ShaderMaterial({
    uniforms: { ...skyUniforms,...heights,pixels:{value:1} }, transparent:true, depthWrite:false, blending:AdditiveBlending, toneMapped:false,
    vertexShader: /* glsl */`
      varying vec3 glow; uniform float pixels;
      ${skyFunctions}
      ${reliefFunctions}
      void main() {
        vec3 p = vec3(position.x,relief(position.xy)+9.,position.y);
        gl_Position = projectionMatrix*viewMatrix*vec4(p,1.);
        float dist = distance(p,cameraPosition), size = clamp(9000./dist,1.6,5.)*pixels;
        gl_PointSize = size;
        float on = step(position.z,smoothstep(.1,.9,night)*.8);
        float air = exp(-dist*.00005*haze);
        glow = mix(vec3(1.,.52,.2),vec3(1.,.82,.55),fract(position.z*37.))*on*air*(.35+fract(position.z*91.))*min(1.,2600./dist+.24)*mix(.5,.16,night);
      }`,
    fragmentShader: "varying vec3 glow; void main() { float r = length(gl_PointCoord-.5)*2.; gl_FragColor = vec4(glow*exp(-r*r*3.5)*smoothstep(1.,.6,r),1.); }",
  }));
  windows.frustumCulled = false;

  /** Metres above the sea near the lake. */
  const level = (x: number, z: number) => {
    const column = Math.floor((x/near.width+.5)*near.columns), row = Math.floor((z/near.depth+.5)*near.rows);
    return column < 0 || row < 0 || column >= near.columns || row >= near.rows ? 0 : a.heights[row*near.columns+column];
  };

  return {
    level,
    parts: [ground(a,nearColor,shades[0].texture,false),ground(b,farColor,shades[1].texture,true),windows],
    heights,
    shade(changed: boolean) {
      if (!shaded) { for (const area of shades) area.draw(); shaded = true; return; }
      // Shadows move slowly, so one area per frame is enough.
      if (changed) stale = [...new Set([...stale,...shades])];
      stale.shift()?.draw();
    },
    lampSize(pixels: number) { (windows.material as ShaderMaterial).uniforms.pixels.value = pixels; },
    lights(on: boolean) { windows.visible = on; },
  };
}
