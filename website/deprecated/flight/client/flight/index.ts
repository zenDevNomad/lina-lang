import { ACESFilmicToneMapping, DirectionalLight, MathUtils, PerspectiveCamera, Scene, Vector2, Vector3, WebGLRenderer } from "three";
import { createPlane } from "./plane";
import { light, pass, setHour, skyFunctions, skyUniforms, type Hour } from "./sky";
import { createWorld, METRES } from "./world";

const { lerp, clamp, smoothstep, degToRad } = MathUtils;
const ease = (t: number) => t*t*t*(t*(6*t-15)+10);

/** One camera setup per section. Angles are in degrees around the plane, distances in units of its model. */
interface Shot {
  around: number; above: number; distance: number;
  look: [number,number,number];
  lens: number;
  /** Where the plane sits in the frame, as a fraction of the viewport from its middle. */
  frame: [number,number];
  roll: number; pitch: number; yaw: number;
  /** Where the pilot looks, from the course of the plane towards its left wing. */
  face: number;
  light: Hour; dark: Hour;
}
type Beat = "hero" | "manifest" | "formats" | "cockpit" | "landing";
const shots: Record<Beat,Shot> = {
  hero: { around:-156,above:-2,distance:13.4,look:[0,.1,0],lens:29,frame:[.235,.03],roll:-8,pitch:3,yaw:6,face:-22,light:"afternoon",dark:"night" },
  manifest: { around:-157,above:-5,distance:19,look:[0,.2,0],lens:32,frame:[.2,-.28],roll:9,pitch:1,yaw:0,face:0,light:"noon",dark:"night" },
  formats: { around:-342,above:17,distance:21,look:[-1,.4,0],lens:38,frame:[.22,.17],roll:-6,pitch:0,yaw:0,face:0,light:"afternoon",dark:"night" },
  cockpit: { around:-337,above:25,distance:2.5,look:[-4.2,0,-1.2],lens:51,frame:[.04,-.145],roll:0,pitch:0,yaw:0,face:128,light:"sunset",dark:"moonset" },
  landing: { around:-350,above:-3,distance:20,look:[0,.2,0],lens:34,frame:[.18,-.3],roll:-12,pitch:2,yaw:0,face:0,light:"dusk",dark:"moonset" },
};
const compact: Partial<Record<Beat,Partial<Shot>>> = {
  hero: { distance:19,frame:[.02,.2] },
  manifest: { distance:27,frame:[.04,-.37] },
  formats: { distance:26,frame:[.02,.3] },
  cockpit: { distance:3.1,lens:47,frame:[-.4,-.2] },
  landing: { distance:29,frame:[.02,-.38] },
};
const tablet: Partial<Record<Beat,Partial<Shot>>> = {
  hero: { distance:17,frame:[.14,.24] },
  manifest: { distance:23,frame:[.12,-.33] },
  formats: { distance:27,frame:[.28,.24] },
  landing: { distance:25,frame:[.06,-.33] },
};

/** The route along the lake in metres. The plane crosses it, enters a cloud and starts over. */
const route = { from:5600, to:-4300, speed:74, height:1480 };

export interface Spot { x: number; y: number; distance: number; visible: boolean }
/** Finds a place in the valley on the screen, by its position and its height above the ground. */
export type Locate = (x: number, z: number, above: number) => Spot;
export interface Flight {
  roll(): void;
  pause(value: boolean): void;
  /** Called after every frame. `reach` is the plane's half span in pixels. */
  watch(callback: (locate: Locate, plane: Spot & {reach: number}, place: number) => void): void;
}

export async function takeOff(canvas: HTMLCanvasElement, ready: () => void, giveUp: () => void): Promise<Flight> {
  const renderer = new WebGLRenderer({canvas,antialias:true,powerPreference:"high-performance"});
  renderer.autoClear = false;
  renderer.toneMapping = ACESFilmicToneMapping;
  renderer.shadowMap.enabled = true;
  const roomy = Math.min(screen.width,screen.height) > 700 && (navigator.hardwareConcurrency || 8) > 4;
  const [world,plane] = await Promise.all([createWorld(renderer,roomy),createPlane(roomy ? 8 : 4)]);

  const scene = new Scene();
  const camera = new PerspectiveCamera(30,1,.05,400);
  const sun = new DirectionalLight();
  sun.castShadow = true;
  sun.shadow.mapSize.setScalar(roomy ? 2048 : 1024);
  sun.shadow.bias = -.0004; sun.shadow.normalBias = .012; sun.shadow.radius = 2;
  Object.assign(sun.shadow.camera,{left:-3.6,right:3.6,top:3.6,bottom:-3.6,near:2,far:26});
  // Up close the camera looks against the sun, so the pilot gets some light from there.
  const fill = new DirectionalLight("#ffe3c4",0);
  scene.add(plane.craft,sun,sun.target,fill,fill.target);
  const cloud = pass(/* glsl */`
    varying vec2 at; uniform float amount; ${skyFunctions}
    void main() {
      float wisps = noise(at*vec2(3.,2.)+time*vec2(1.7,.3))*.6+noise(at*vec2(9.,5.)+time*vec2(3.1,.4))*.4;
      vec3 color = skyAt(vec3(0.,1.,0.))*1.3+sunColor*.07;
      gl_FragColor = vec4(color*(.9+.2*wisps),smoothstep(0.,1.,amount*1.7-(1.-amount)*wisps*1.3));
      #include <tonemapping_fragment>
      #include <colorspace_fragment>
    }`,{...skyUniforms,amount:{value:0}},{transparent:true,toneMapped:true});

  const order = Object.keys(shots) as Beat[];
  const beats = order.map(name => document.querySelector<HTMLElement>(`[data-beat="${name}"]`)!);
  const covers = document.querySelectorAll<HTMLElement>("[data-cover]");
  const root = document.documentElement;
  const pointer = new Vector2(), steer = new Vector2();
  let hovering = false, width = 0, height = 0, narrow = false;
  let ratio = Math.min(devicePixelRatio,roomy ? 1.5 : 1.25), slow = 0, cloudy = true, stopped = false;
  let marks: [number,number][] = [];

  function measure() {
    marks = beats.map(beat => {
      const top = beat.getBoundingClientRect().top+scrollY;
      return [top,top+Math.max(0,beat.offsetHeight-innerHeight)];
    });
    if (width === canvas.clientWidth && height === canvas.clientHeight && renderer.getPixelRatio() === ratio) return;
    width = canvas.clientWidth; height = canvas.clientHeight;
    narrow = width < 760;
    renderer.setPixelRatio(ratio);
    renderer.setSize(width,height,false);
    // The landscape is softer than the plane, so it needs fewer pixels.
    const share = Math.min(1,1.05/ratio);
    world.resize(Math.ceil(canvas.width*share),Math.ceil(canvas.height*share));
  }
  new ResizeObserver(measure).observe(canvas);
  new ResizeObserver(measure).observe(document.body);
  measure();

  addEventListener("pointermove",event => {
    hovering = event.pointerType !== "touch";
    pointer.set(event.clientX/innerWidth*2-1,1-event.clientY/innerHeight*2);
  },{passive:true});
  root.addEventListener("pointerleave",() => { hovering = false; pointer.set(0,0); });

  /** Scroll position as a place between two sections: 1.5 is halfway from the second to the third. */
  function progress() {
    const y = scrollY;
    for (let i=0; i<marks.length; i++) {
      if (y <= marks[i][1]) {
        if (y >= marks[i][0] || i === 0) return i;
        return i-1+(y-marks[i-1][1])/(marks[i][0]-marks[i-1][1]);
      }
    }
    return marks.length-1;
  }

  const setup = (index: number): Shot => ({...shots[order[index]],...(narrow ? compact : width < 1120 ? tablet : {})[order[index]]});
  let place = progress(), clock = 0, last = 0, still = false, watcher: Parameters<Flight["watch"]>[0] | undefined;
  let spin = 1, reflected = -9;
  let night = root.dataset.theme === "dark" ? 1 : 0;
  const at = new Vector3(route.from,route.height,0), tail = new Vector3(), look = new Vector3(), point = new Vector3();

  /** A point of the plane's scene on the screen. */
  function project(point: Vector3): Spot {
    const distance = point.distanceTo(camera.position)*METRES;
    const ahead = point.applyMatrix4(camera.matrixWorldInverse).z < 0;
    point.applyMatrix4(camera.projectionMatrix);
    return { x:(point.x+1)/2*width, y:(1-point.y)/2*height, distance, visible:ahead && Math.abs(point.x) < 1.1 && Math.abs(point.y) < 1.1 };
  }

  const locate: Locate = (x,z,above) => {
    look.set(x,world.level(x,z)+above,z);
    const clear = world.clear(tail.copy(camera.position).multiplyScalar(METRES).add(at),look);
    const spot = project(point.copy(look).sub(at).divideScalar(METRES));
    return {...spot,visible:spot.visible && clear};
  };

  function frame(now: number) {
    if (stopped) return;
    requestAnimationFrame(frame);
    const real = Math.min(.05,(now-last)/1000);
    last = now;
    if (document.hidden || [...covers].some(cover => {
      const box = cover.getBoundingClientRect();
      return box.top <= 0 && box.bottom >= innerHeight;
    })) return;
    tuneResolution(real);
    const delta = still ? 0 : real;
    clock += delta;
    light.time.value = clock;
    place += (progress()-place)*(1-Math.exp(-5*real));
    night += ((root.dataset.theme === "dark" ? 1 : 0)-night)*(1-Math.exp(-3*real));
    spin = Math.min(1,spin+real/2.1);
    steer.x += ((hovering ? pointer.x : 0)-steer.x)*(1-Math.exp(-2.6*real));
    steer.y += ((hovering ? pointer.y : 0)-steer.y)*(1-Math.exp(-2.6*real));

    const index = Math.min(order.length-2,Math.floor(place));
    const a = setup(index), b = setup(index+1), mix = ease(clamp(place-index,0,1));
    const blend = (key: "around"|"above"|"distance"|"lens"|"roll"|"pitch"|"yaw"|"face") => lerp(a[key],b[key],mix);

    // The theme moves the sun: the light turns through dusk on the way to night.
    const hourMix = smoothstep(mix,.05,.95);
    if (night > .5) setHour(a.dark,b.dark,hourMix); else setHour(a.light,b.light,hourMix);
    if (night > .004 && night < .996) {
      const day = night < .5;
      setHour(day ? (hourMix < .5 ? a.light : b.light) : (hourMix < .5 ? a.dark : b.dark),"dusk",1-Math.abs(night*2-1));
    }

    at.x -= route.speed*delta;
    if (at.x < route.to) at.x = route.from;
    at.z = 60-at.x*.11;
    at.y = route.height+Math.sin(clock*.11)*30;
    const hidden = 1-smoothstep(Math.min(at.x-route.to,route.from-at.x),30,190);
    cloud.material.uniforms.amount.value = clock > 4 ? hidden : 0;

    // Close behind the pilot, the camera rides along and small movements already fill the frame.
    const close = smoothstep(1-Math.abs(place-3),0,.8), loose = 1-.75*close;
    const { craft } = plane;
    craft.position.set(
      Math.sin(clock*.5)*.14*loose,
      (Math.sin(clock*.83)*.11+Math.sin(clock*2.1)*.02+steer.y*.3)*loose,
      Math.sin(clock*.41)*.16*loose,
    );
    craft.rotation.set(
      degToRad(blend("roll"))+(.045*Math.sin(clock*.6)+.008*Math.sin(clock*3.7)-steer.x*.2)*loose+ease(spin)*Math.PI*2,
      degToRad(blend("yaw"))+(.02*Math.sin(clock*.47)-steer.x*.1)*loose,
      degToRad(-blend("pitch"))+(.016*Math.sin(clock*.9)+.004*Math.sin(clock*4.3)-steer.y*.09)*loose,
    );
    plane.animate(clock,steer,light.night.value,degToRad(blend("face")));
    craft.updateMatrixWorld(true);

    const around = degToRad(blend("around")-steer.x*3*loose), above = degToRad(blend("above")+steer.y*1.5*loose);
    const far = blend("distance");
    camera.position.set(Math.cos(around)*Math.cos(above)*far,Math.sin(above)*far,Math.sin(around)*Math.cos(above)*far);
    look.set(...a.look).lerp(tail.set(...b.look),mix);
    camera.position.addScaledVector(craft.position,close);
    look.addScaledVector(craft.position,close);
    camera.lookAt(look);
    fill.position.copy(camera.position).y += 1;
    fill.target.position.copy(craft.position);
    // The moon is hard on a face, so it steps back there; by day the soft light fills the shade.
    fill.intensity = .5+close*(2-1.5*light.night.value);
    camera.fov = blend("lens");
    camera.aspect = width/height;
    camera.setViewOffset(width,height,-lerp(a.frame[0],b.frame[0],mix)*width,-lerp(a.frame[1],b.frame[1],mix)*height,width,height);
    camera.updateMatrixWorld();

    const changed = world.update();
    if (clock-reflected > (changed ? .4 : 5) || !scene.environment) { scene.environment = world.reflect(at); reflected = clock; }
    sun.position.copy(light.sunDirection.value).multiplyScalar(13);
    sun.color.copy(light.sunColor.value).multiplyScalar(1-.55*close*light.night.value);
    renderer.toneMappingExposure = light.exposure;
    world.draw(camera,at);
    renderer.clearDepth();
    renderer.render(scene,camera);
    if (cloud.material.uniforms.amount.value > .001) cloud.draw(renderer,null);
    if (watcher) {
      const spot = project(point.copy(craft.position));
      watcher(locate,{...spot,reach:3*METRES/spot.distance*height/2/Math.tan(degToRad(camera.fov/2))},place);
    }
  }

  /** Trade pixels for smoothness when a device can't keep up, then clouds, then the whole flight. */
  function tuneResolution(delta: number) {
    if (clock < 3) return;
    slow = delta > .024 ? slow+1 : Math.max(0,slow-.5);
    if (slow < 40) return;
    slow = 0;
    if (ratio > .7) { ratio = Math.max(.65,ratio*.8); measure(); }
    else if (cloudy) { cloudy = false; world.clouds(false); }
    else { stopped = true; renderer.dispose(); giveUp(); }
  }

  setHour(...(night ? [setup(0).dark,setup(0).dark] : [setup(0).light,setup(0).light]) as [Hour,Hour],0);
  await renderer.compileAsync(scene,camera);
  last = performance.now();
  requestAnimationFrame(now => { frame(now); ready(); });
  return {
    roll() { if (spin === 1 && !still) spin = 0; },
    pause(value) { still = value; },
    watch(callback) { watcher = callback; },
  };
}
