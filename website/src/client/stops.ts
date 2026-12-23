import type { Flight } from "./flight";

/** One stop every so many metres along the shores of the lake. */
const spacing = 1500, nearest = 2100;

/**
 * Company systems as places on the ground. The systems repeat along the route,
 * so that each is somewhere ahead of the plane, and a line leads from the plane
 * to the one that is served.
 */
export function stops(box: HTMLElement) {
  const tags = [...box.querySelectorAll<HTMLElement>("[data-system]")];
  const line = box.querySelector("path")!;
  let current = "";
  type Watcher = Parameters<Flight["watch"]>[0];
  return {
    show(id: string) {
      current = id;
      for (const tag of tags) tag.toggleAttribute("data-current",tag.dataset.system === id);
    },
    update(...[project,plane,place]: Parameters<Watcher>) {
      const near = Math.max(0,1-Math.abs(place-2)*2.6);
      box.style.opacity = String(near);
      if (!near) return;
      let path = "";
      tags.forEach((tag,i) => {
        // The next stop of this system that is still ahead of the plane.
        const lap = spacing*tags.length, ahead = plane.at-nearest;
        const x = i*spacing+Math.floor((ahead-i*spacing)/lap)*lap;
        const z = 60-x*.11-1450;
        const foot = project(x,570,z), sign = project(x,830+(i%2)*230,z);
        const far = plane.at-x, shown = sign.visible ? Math.min(1,(nearest+lap-far)/500,(far-nearest)/350) : 0;
        tag.style.transform = `translate(${sign.x.toFixed(1)}px,${sign.y.toFixed(1)}px) translate(-50%,-100%)`;
        tag.style.setProperty("--pole",`${Math.max(0,foot.y-sign.y).toFixed(0)}px`);
        tag.style.opacity = String(Math.max(0,shown));
        if (tag.dataset.system === current && shown > .3) {
          const bend = Math.min(plane.y,sign.y)-Math.abs(plane.x-sign.x)*.16;
          path = `M${plane.x.toFixed(1)} ${plane.y.toFixed(1)}Q${((plane.x+sign.x)/2).toFixed(1)} ${bend.toFixed(1)} ${sign.x.toFixed(1)} ${(sign.y-34).toFixed(1)}`;
        }
      });
      line.setAttribute("d",path);
    },
  };
}
