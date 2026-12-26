import type { Flight, Spot } from "./flight";

/**
 * Villages on the shore and above it, in metres along the lake and across it. Each is the position of a
 * real house from scene/valley.py, so every sign stands where a company could be.
 */
const places = [
  [6144,-1056],[5354,-1555],[4749,-2065],[4499,-1748],[3612,-1955],[3238,-1991],[2682,-1924],[1826,-1644],[1533,-1430],[807,-1449],[201,-1226],
  [-505,-1152],[-430,1105],[-1231,-1237],[-1891,1609],[-1990,-896],[-2521,-807],[-3008,-597],[-3971,-395],[-4404,-499],[-4895,-589],[-5503,-544],
  [-5842,1056],[-6010,-500],[-6514,1034],[-7141,-627],[-7932,-260],[-8309,114],[-8621,615],[-9192,-269],[-9335,1970],[-9576,-755],
  [-4090,-3964],[-4882,-4000],[-5195,-3520],[-5633,-4598],[-5675,-3811],[-6248,-4137],[-6721,-4532],[-6774,-3921],[-7413,-4444],[-7419,-3840],
  [-8035,-3773],[-8242,-4308],[-9439,-2811],[-10026,-3531],[-10123,-1951],
] as const;
/** Lengths of the poles in pixels. Neighbours start with different ones, and a sign that has no room takes another. */
const poles = [96,54,138,24];

type System = [id: string, system: string, format: string];
type Box = { left: number; right: number; top: number; bottom: number };
const apart = (a: Box, b: Box) => a.right < b.left || a.left > b.right || a.bottom < b.top || a.top > b.bottom;

/** Company systems as places on the ground, and a line from the plane to the one that is served. */
export function stops(box: HTMLElement, covers: HTMLElement[]) {
  const systems = JSON.parse(box.dataset.systems!) as System[];
  const line = box.querySelector("path")!;
  const signs = places.map(([x,z],i) => {
    const tag = document.createElement("span");
    const pole = poles[i%3];
    box.append(tag);
    const sign = { x, z, pole, goal: pole, tag, system: systems[i%systems.length], width: 0, height: 0, open: false, foot: undefined as Spot | undefined };
    write(sign);
    return sign;
  });
  type Sign = { tag: HTMLElement; system: System; width: number; height: number };
  let current = "", target: typeof signs[number] | undefined;

  function write(sign: Sign) {
    const [,system,format] = sign.system, name = document.createElement("b");
    name.textContent = system;
    sign.tag.replaceChildren(name,` ${format}`);
    sign.width = 0;
  }

  /** The current format goes to a village in view, which takes over its sign if it has another one. */
  function choose() {
    const open = signs.filter(sign => sign.open);
    target = open.find(sign => sign.system[0] === current) ?? open.sort((a,b) => a.foot!.distance-b.foot!.distance)[0];
    if (!target || target.system[0] === current) return;
    // The two signs trade places, so no system is there twice.
    for (const sign of signs) if (sign.system[0] === current) { sign.system = target.system; write(sign); }
    target.system = systems.find(([id]) => id === current)!;
    write(target);
  }

  return {
    show(id: string) { current = id; target = undefined; },
    update(...[locate,plane,place]: Parameters<Parameters<Flight["watch"]>[0]>) {
      const near = Math.abs(place-2) < .3;
      box.toggleAttribute("data-open",near);
      if (!near) return;
      // A sign shows only where its whole pole and its village are in plain sight.
      const taken: Box[] = covers.map(item => { const { left, right, top, bottom } = item.getBoundingClientRect(); return { left:left < innerWidth/2 ? 0 : left, right, top, bottom }; });
      taken.push({ left:plane.x-plane.reach, right:plane.x+plane.reach, top:plane.y-plane.reach*.55, bottom:plane.y+plane.reach*.55 });
      // The target takes its room first, then the signs that show already, then the nearest ones.
      const rank = (sign: typeof signs[number]) => sign === target ? 0 : sign.open ? 1 : 2;
      const found = signs.map(sign => ({sign,foot:locate(sign.x,sign.z,8)}))
        .sort((a,b) => rank(a.sign)-rank(b.sign) || a.foot.distance-b.foot.distance);
      for (const { sign, foot } of found) {
        sign.foot = foot;
        if (!sign.width) { sign.width = sign.tag.offsetWidth; sign.height = sign.tag.offsetHeight; }
        const half = sign.width/2+6;
        const area = (pole: number) => ({ left:foot.x-half, right:foot.x+half, top:foot.y-pole-sign.height-6, bottom:foot.y+4 });
        const fits = (pole: number) => {
          const box = area(pole);
          return box.left > 0 && box.right < innerWidth && box.top > 0 && taken.every(other => apart(box,other));
        };
        const goal = foot.visible && foot.distance > 1300 && foot.distance < 11000 ? [sign.goal,...poles].find(fits) : undefined;
        if (goal) { taken.push(area(goal)); sign.pole = sign.open ? sign.pole+(goal-sign.pole)*.1 : goal; sign.goal = goal; }
        sign.open = goal !== undefined;
        sign.tag.style.setProperty("--pole",`${sign.pole.toFixed(1)}px`);
        sign.tag.toggleAttribute("data-open",sign.open);
        sign.tag.style.transform = `translate(${foot.x.toFixed(1)}px,${(foot.y-sign.pole).toFixed(1)}px) translate(-50%,-100%)`;
      }
      if (!target?.open) choose();
      for (const sign of signs) sign.tag.toggleAttribute("data-current",sign === target);
      const foot = target?.foot;
      const bend = foot && Math.min(plane.y,foot.y)-Math.abs(plane.x-foot.x)*.16;
      line.setAttribute("d",foot ? `M${plane.x.toFixed(1)} ${plane.y.toFixed(1)}Q${((plane.x+foot.x)/2).toFixed(1)} ${bend!.toFixed(1)} ${foot.x.toFixed(1)} ${foot.y.toFixed(1)}` : "");
    },
  };
}
