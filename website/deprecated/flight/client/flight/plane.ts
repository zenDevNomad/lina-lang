import {
  BufferAttribute, BufferGeometry, CircleGeometry, DoubleSide, DynamicDrawUsage, Group, MathUtils, Mesh, MeshPhysicalMaterial, MeshStandardMaterial, Object3D,
  ShaderMaterial, Sprite, SpriteMaterial, CanvasTexture, AdditiveBlending, SRGBColorSpace, TextureLoader, Vector2,
} from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { MeshoptDecoder } from "three/examples/jsm/libs/meshopt_decoder.module.js";
import colorFile from "../../assets/biplane-color.webp?url";
import modelFile from "../../assets/biplane.glb?url";
import normalFile from "../../assets/biplane-normal.webp?url";
import surfaceFile from "../../assets/biplane-surface.webp?url";
import skinFile from "../../assets/pilot.webp?url";

const { sin, cos, PI, min } = Math;

/** The pilot's scarf in the slipstream. */
function silk() {
  const steps = 40;
  const shape = new BufferGeometry();
  const points = new BufferAttribute(new Float32Array((steps+1)*6),3).setUsage(DynamicDrawUsage);
  shape.setAttribute("position",points);
  shape.setIndex(Array.from({length:steps},(_,i) => [i*2,i*2+1,i*2+2,i*2+1,i*2+3,i*2+2]).flat());
  const ribbon = new Mesh(shape,new MeshStandardMaterial({color:"#0b7f90",roughness:.62,side:DoubleSide}));
  ribbon.frustumCulled = false;
  ribbon.castShadow = true;
  return { ribbon, wave(time: number) {
    for (let i=0; i<=steps; i++) {
      const f = i/steps, phase = f*9-15*time, loose = min(f*4,1);
      const x = .41+.72*f, up = .575+.05*f+.024*sin(phase*1.3+1)*loose, side = .02+.045*sin(phase)*f+.012*sin(phase*2.7)*f;
      const lean = .5*sin(phase*.7);
      for (const j of [-1,1]) points.setXYZ(i*2+(j+1)/2,x,up+j*.034*cos(lean),side+j*.034*sin(lean));
    }
    points.needsUpdate = true;
    shape.computeVertexNormals();
  } };
}

/** At full speed only the spinner stays visible; the disc below stands in for the blades. */
function hideBlades(propeller: Object3D) {
  propeller.traverse(part => {
    if (!(part instanceof Mesh)) return;
    const { index, attributes: { position } } = part.geometry as BufferGeometry, kept: number[] = [];
    for (let i=0; i<index!.count; i+=3) {
      const corners = [0,1,2].map(j => index!.getX(i+j));
      if (corners.every(j => Math.hypot(position.getY(j),position.getZ(j)) < .2)) kept.push(...corners);
    }
    part.geometry.setIndex(kept);
  });
}

/** What a spinning propeller leaves on film: a faint disc with two soft streaks. */
function propellerBlur() {
  return new Mesh(new CircleGeometry(1.01,64).rotateY(-PI/2),new ShaderMaterial({
    transparent: true, depthWrite: false, side: DoubleSide,
    vertexShader: "varying vec2 p; void main() { p = position.yz; gl_Position = projectionMatrix*modelViewMatrix*vec4(position,1.); }",
    fragmentShader: `varying vec2 p; void main() {
      float r = length(p), a = atan(p.y,p.x);
      float streak = pow(abs(cos(a)),7.)*.75+.25*pow(abs(cos(a+.5)),3.);
      float disc = smoothstep(.15,.3,r)*smoothstep(1.01,.985,r);
      float tip = smoothstep(.85,.87,r), red = smoothstep(.905,.92,r);
      vec3 color = mix(vec3(.018,.024,.036),mix(vec3(.55,.5,.38),vec3(.42,.05,.02),red),tip);
      gl_FragColor = vec4(color,disc*(.07+.3*streak)*mix(1.,.7,tip));
      #include <tonemapping_fragment>
      #include <colorspace_fragment>
    }`,
  }));
}

/** Position lights: red on the left wing, green on the right, white on the tail. */
function lamp(color: string, x: number, y: number, z: number, size: number) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const ctx = canvas.getContext("2d")!, glow = ctx.createRadialGradient(32,32,0,32,32,32);
  glow.addColorStop(0,"#fff"); glow.addColorStop(.12,color); glow.addColorStop(.4,color+"30"); glow.addColorStop(1,color+"00");
  ctx.fillStyle = glow; ctx.fillRect(0,0,64,64);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const light = new Sprite(new SpriteMaterial({map,blending:AdditiveBlending,depthWrite:false,transparent:true,toneMapped:false}));
  light.position.set(x,y,z); light.scale.setScalar(size);
  return light;
}

export async function createPlane(sharpness: number) {
  const textures = new TextureLoader();
  const [{ scene },map,normalMap,surface,face] = await Promise.all([
    new GLTFLoader().setMeshoptDecoder(MeshoptDecoder).loadAsync(modelFile),
    ...[colorFile,normalFile,surfaceFile,skinFile].map(file => textures.loadAsync(file)),
  ] as const);
  for (const texture of [map,normalMap,surface,face]) { texture.flipY = false; texture.anisotropy = sharpness; }
  map.colorSpace = face.colorSpace = SRGBColorSpace;
  const paint = new MeshPhysicalMaterial({
    map, normalMap, normalScale:new Vector2(1,-1), roughnessMap:surface, metalnessMap:surface, aoMap:surface, roughness:1, metalness:1, clearcoat:.32, clearcoatRoughness:.16,
  });
  const glass = new MeshPhysicalMaterial({color:"#cfe0e2",roughness:.04,metalness:0,transparent:true,opacity:.2,envMapIntensity:1.6,side:DoubleSide,depthWrite:false});
  const skin = new MeshPhysicalMaterial({map:face,roughness:.5,clearcoat:.12,clearcoatRoughness:.45});
  const craft = new Group(), model = scene.getObjectByName("Plane")!;
  craft.rotation.order = "YZX";
  craft.add(model);
  model.traverse(part => {
    if (!(part instanceof Mesh)) return;
    const { name } = part.material as MeshStandardMaterial, clear = name === "Glass";
    part.material = clear ? glass : name === "Skin" ? skin : paint;
    part.castShadow = part.receiveShadow = !clear;
  });
  const propeller = model.getObjectByName("Propeller")!, pilot = model.getObjectByName("Pilot")!, head = model.getObjectByName("Head")!;
  hideBlades(propeller);
  const scarf = silk(), blur = propellerBlur();
  blur.position.set(-1.9,.025,0);
  const lamps = [lamp("#ff2a1a",-.62,.97,2.9,.62),lamp("#2bff7a",-.62,.97,-2.9,.62),lamp("#ffffff",2.52,.02,0,.4)];
  model.add(blur,scarf.ribbon,...lamps);
  const pilotHeight = pilot.position.y;
  return { craft, /** The pilot looks in the direction `face`, an angle to the course of the plane. */
  animate(time: number, look: {x: number; y: number}, night: number, face: number) {
    propeller.rotation.x = time*31;
    blur.rotation.x = time*4.3;
    scarf.wave(time);
    const turn = face+.14*sin(time*.6)+look.x*.3;
    pilot.rotation.set(.02*sin(time*3.1),turn*.32,.02*sin(time*2.3)-look.y*.05);
    head.rotation.set(.03*sin(time*1.7),turn*.68,.03*sin(time*2.3+1)-look.y*.1-.05*turn);
    pilot.position.y = pilotHeight+.0025*sin(17*time);
    const shine = MathUtils.smoothstep(night,.15,.8);
    for (const light of lamps) { light.visible = shine > 0; (light.material as SpriteMaterial).opacity = shine; }
  } };
}
