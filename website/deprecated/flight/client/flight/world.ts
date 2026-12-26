import {
  CubeCamera, DepthTexture, HalfFloatType, LinearFilter, Matrix4, PerspectiveCamera, PMREMGenerator, Scene, UnsignedIntType, Vector2, Vector3, WebGLCubeRenderTarget, WebGLRenderTarget,
  Mesh, BoxGeometry, MathUtils, ShaderMaterial, BackSide, type Texture, type WebGLRenderer,
} from "three";
import { createClouds } from "./clouds";
import { createSky, light, pass, skyFunctions, skyUniforms } from "./sky";
import { createValley } from "./valley";

const { lerp } = MathUtils;

/** One unit of the plane model in metres. */
export const METRES = 1.56;

/**
 * Everything behind the plane, drawn in metres into its own buffers: terrain and
 * sky first, then clouds at a lower resolution, then both onto the canvas.
 */
export async function createWorld(renderer: WebGLRenderer, rich: boolean) {
  const sky = createSky(renderer);
  const valley = await createValley(renderer,rich);
  const scene = new Scene();
  const dome = new Mesh(new BoxGeometry(2,2,2),new ShaderMaterial({
    uniforms: skyUniforms, side:BackSide, depthWrite:false, toneMapped:false,
    vertexShader: "varying vec3 ray; void main() { ray = position; vec4 p = projectionMatrix*mat4(mat3(viewMatrix))*vec4(position,1.); gl_Position = p.xyww; }",
    fragmentShader: /* glsl */`
      varying vec3 ray; ${skyFunctions}
      void main() {
        vec3 d = normalize(ray), color = skyAt(d);
        float m = dot(d,sunDirection), moon = max(0.,night-.8)*5.;
        // High, thin ice clouds.
        if (d.y > .015) {
          vec2 p = d.xz/(d.y+.12)*2.3+time*.0006;
          float veil = noise(p*vec2(1.,3.4)+noise(p*1.7)*1.4)*.55+noise(p*vec2(2.6,8.))*.3+noise(p*vec2(6.,17.))*.15;
          veil = smoothstep(.46,.95,veil)*smoothstep(.015,.2,d.y)*.5;
          color = mix(color,color*.75+sunColor*(.035+.05*pow(max(m,0.),6.)),veil);
        }
        color += sunColor*(smoothstep(.99994,.99997,m)*mix(24.,5.,moon)+pow(max(m,0.),900.)*.35*(1.-moon*.8));
        if (moon > 0. && d.y > 0.) {
          vec2 s = vec2(atan(d.z,d.x)*160.,d.y*190.); vec2 cell = floor(s); float chance = hash(cell);
          float star = step(.972,chance)*smoothstep(.34,.0,length(fract(s)-.5-.3*(vec2(hash(cell+3.),hash(cell+7.))-.5)));
          color += vec3(.8,.9,1.)*star*moon*.055*fract(chance*517.)*smoothstep(0.,.25,d.y);
        }
        gl_FragColor = vec4(color,1.);
      }`,
  }));
  dome.frustumCulled = false; dome.renderOrder = -1;
  scene.add(dome,...valley.parts);

  const depth = new DepthTexture(1,1,UnsignedIntType);
  const view = new WebGLRenderTarget(1,1,{type:HalfFloatType,depthTexture:depth,samples:rich ? 2 : 0});
  const mist = new WebGLRenderTarget(1,1,{type:HalfFloatType,depthBuffer:false,minFilter:LinearFilter,magFilter:LinearFilter});
  const clouds = createClouds();
  clouds.uniforms.depth.value = depth;
  clouds.uniforms.steps.value = rich ? 90 : 34;
  const texel = { value:new Vector2() };
  const join = pass(/* glsl */`
    varying vec2 at; uniform sampler2D view, mist; uniform vec2 texel; uniform float clouds, night;
    void main() {
      vec4 far = texture2D(view,at), near = vec4(0);
      // Average the dither pattern away.
      for (int x=-1; x<2; x++) for (int y=-1; y<2; y++) near += texture2D(mist,at+vec2(x,y)*texel)*(x == 0 ? 2. : 1.)*(y == 0 ? 2. : 1.)/16.;
      gl_FragColor = vec4(mix(far.rgb,far.rgb*(1.-near.a)+near.rgb,clouds),1.);
      // Eyes see little color by moonlight.
      float grey = dot(gl_FragColor.rgb,vec3(.25,.6,.15));
      gl_FragColor.rgb = mix(gl_FragColor.rgb,grey*vec3(.72,.94,1.35),max(0.,night-.8)*3.1);
      vec2 c = at-.5; gl_FragColor.rgb *= 1.-dot(c,c)*.36;
      #include <tonemapping_fragment>
      #include <colorspace_fragment>
    }`,{view:{value:view.texture},mist:{value:mist.texture},texel,clouds:{value:1},night:light.night},{toneMapped:true});

  const camera = new PerspectiveCamera(30,1,12,90000);
  camera.matrixAutoUpdate = false;
  const inverse = new Matrix4();
  const probe = new WebGLCubeRenderTarget(128,{type:HalfFloatType,generateMipmaps:true}), eyes = new CubeCamera(5,90000,probe);
  const generator = new PMREMGenerator(renderer);
  let reflections: WebGLRenderTarget | undefined, cloudy = true;

  return {
    resize(width: number, height: number) {
      view.setSize(width,height);
      const share = rich ? .5 : .36;
      mist.setSize(Math.ceil(width*share),Math.ceil(height*share));
      texel.value.set(1/mist.width,1/mist.height);
      valley.lampSize(height/900);
    },
    /** Redraw what depends on the sun. */
    update() {
      const changed = sky.update();
      valley.shade(changed);
      valley.lights(light.night.value > .1);
      return changed;
    },
    /** What the plane reflects at a place over the lake. */
    reflect(at: Vector3): Texture {
      eyes.position.copy(at);
      renderer.autoClear = true;
      eyes.update(renderer,scene);
      renderer.autoClear = false;
      const next = generator.fromCubemap(probe.texture);
      reflections?.dispose();
      reflections = next;
      return next.texture;
    },
    /** Draw the background for a camera of the plane's scene. */
    draw(lens: PerspectiveCamera, plane: Vector3) {
      camera.matrixWorld.copy(lens.matrixWorld);
      const e = camera.matrixWorld.elements;
      e[12] = e[12]*METRES+plane.x; e[13] = e[13]*METRES+plane.y; e[14] = e[14]*METRES+plane.z;
      camera.matrixWorldInverse.copy(camera.matrixWorld).invert();
      camera.fov = lens.fov; camera.aspect = lens.aspect; camera.view = lens.view;
      camera.updateProjectionMatrix();
      camera.matrixWorldAutoUpdate = false;
      renderer.setRenderTarget(view);
      renderer.clear();
      renderer.render(scene,camera);
      if (cloudy) {
        clouds.uniforms.unproject.value.multiplyMatrices(camera.matrixWorld,inverse.copy(camera.projectionMatrixInverse));
        clouds.uniforms.eye.value.setFromMatrixPosition(camera.matrixWorld);
        clouds.draw(renderer,mist);
      }
      join.draw(renderer,null);
    },
    level: valley.level,
    /** Whether no mountain stands between two points. */
    clear(from: Vector3, to: Vector3) {
      for (let t=.02; t<.985; t+=.015) {
        if (valley.level(lerp(from.x,to.x,t),lerp(from.z,to.z,t)) > lerp(from.y,to.y,t)) return false;
      }
      return true;
    },
    clouds(on: boolean) { cloudy = on; join.material.uniforms.clouds.value = on ? 1 : 0; },
    camera, scene,
  };
}
export type World = Awaited<ReturnType<typeof createWorld>>;
