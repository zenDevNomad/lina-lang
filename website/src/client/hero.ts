import { END, machine } from "./machine";

const root = document.documentElement;
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const one = <T extends Element>(selector: string) => document.querySelector<T>(selector)!;
const hero = one<HTMLElement>(".hero"), canvas = one<HTMLCanvasElement>("#machine"), again = one<HTMLButtonElement>("#again");

const YAW = -.42, PITCH = .16, OPEN = 1.3;
/** Turns the flat mark on the page into the machine, which goes through all shapes once. Without WebGL, the mark stays. */
export function start() {
  const drawing = machine(canvas,one("#mark"));
  if (!drawing) return;
  let time = calm.matches ? END : -.5, playing = !calm.matches, shown = calm.matches ? OPEN : 0;
  let yaw = calm.matches ? YAW : 0, pitch = calm.matches ? PITCH : 0;
  let last = 0, frame = 0, slow = 0, frames = 0, visible = false;
  const pointer = { x:0, y:0 };

  function draw() {
    const drawn = drawing!.draw(time,yaw,pitch,root.dataset.theme === "dark");
    if (drawn) { hero.dataset.live = ""; again.disabled = false; }
    return drawn;
  }
  function tick(now: number) {
    frame = 0;
    if (!visible) return;
    // The time of a frame can lie before the event that asked for it.
    const step = Math.min(Math.max(now-last,0)/1000,.05);
    last = now;
    // Slow graphics chips get fewer pixels.
    if (step > .024) slow++;
    if (++frames === 45) { if (slow > 20) drawing!.coarser(); slow = frames = 0; }
    if (!draw()) return wake();
    if (calm.matches && !playing) return;
    shown = Math.min(shown+step,OPEN);
    if (playing) time = Math.min(time+step,END);
    if (time === END) play(false);
    const open = 1-(1-shown/OPEN)**3, away = scrollY/innerHeight, ease = Math.min(step*9,1);
    const turn = (YAW+pointer.x*.55-away*.9)*open-yaw, tilt = (PITCH-pointer.y*.3+away*.35)*open-pitch;
    yaw += turn*ease;
    pitch += tilt*ease;
    // Once everything rests, nothing is drawn until someone does something.
    if (playing || shown < OPEN || Math.abs(turn)+Math.abs(tilt) > .0005) wake();
  }
  function wake() {
    if (frame || !visible) return;
    if (performance.now()-last > 100) last = performance.now();
    frame = requestAnimationFrame(tick);
  }

  function play(on: boolean) {
    playing = on;
    hero.toggleAttribute("data-playing",on);
    again.setAttribute("aria-label",on ? "Pause the animation" : "Play the animation");
  }

  play(playing);
  new ResizeObserver(() => { drawing.measure(); draw(); wake(); }).observe(hero);
  new MutationObserver(draw).observe(root,{ attributeFilter:["data-theme"] });
  new IntersectionObserver(entries => { visible = entries.at(-1)!.isIntersecting; wake(); }).observe(hero);
  addEventListener("scroll",wake,{ passive:true });
  hero.addEventListener("pointermove",event => {
    if (event.pointerType !== "mouse") return;
    pointer.x = event.clientX/innerWidth-.5;
    pointer.y = event.clientY/innerHeight-.5;
    wake();
  });
  again.addEventListener("click",() => { if (time === END) time = 0; play(!playing); wake(); });
  canvas.addEventListener("webglcontextlost",() => { visible = false; again.disabled = true; delete hero.dataset.live; });
}
