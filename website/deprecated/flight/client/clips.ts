import type { Flight } from "./flight";

/**
 * The flight as short films, for phones. They look the same as the live flight
 * but leave the graphics chip and the memory to the page.
 */
export function clips(stage: HTMLElement): Pick<Flight,"pause"> {
  const root = document.documentElement;
  const beats = [...document.querySelectorAll<HTMLElement>("[data-beat]")];
  const scenes = new Map<string,{box: HTMLElement; video: HTMLVideoElement}>();
  let current = "", held = false;

  function scene(name: string) {
    let found = scenes.get(name);
    if (!found) {
      const box = document.createElement("div"), video = document.createElement("video");
      // The still picture shows until the film plays, or for good where the phone saves power.
      box.style.backgroundImage = `url(${stage.dataset.films}${name}.webp)`;
      Object.assign(video,{muted:true,loop:true,playsInline:true,preload:"auto",src:`${stage.dataset.films}${name}.mp4`});
      video.addEventListener("playing",() => { video.dataset.playing = ""; });
      box.append(video);
      stage.append(box);
      found = {box,video};
      scenes.set(name,found);
    }
    return found;
  }
  const play = (video: HTMLVideoElement) => { if (!held) video.play().catch(() => {}); };

  function update() {
    const theme = root.dataset.theme === "dark" ? "dark" : "light";
    const index = Math.max(0,beats.findLastIndex(beat => beat.getBoundingClientRect().top < innerHeight*.6));
    const name = `${beats[index].dataset.beat}-${theme}`;
    if (name === current) return;
    current = name;
    const { box, video } = scene(name);
    // Keep only this film and the next one in memory.
    const next = beats[index+1] && `${beats[index+1].dataset.beat}-${theme}`;
    for (const [key,item] of scenes) {
      item.box.toggleAttribute("data-current",item.box === box);
      if (item.box === box || key === next) continue;
      item.video.pause();
      setTimeout(() => {
        if (key === current || scenes.get(key) !== item) return;
        item.video.removeAttribute("src");
        item.video.load();
        item.box.remove();
        scenes.delete(key);
      },900);
    }
    play(video);
    if (next) setTimeout(() => { if (name === current) scene(next); },600);
  }
  addEventListener("scroll",update,{passive:true});
  addEventListener("resize",update);
  new MutationObserver(update).observe(root,{attributeFilter:["data-theme"]});
  document.addEventListener("visibilitychange",() => { if (!document.hidden) play(scene(current).video); });
  update();
  return { pause(value) {
    held = value;
    const { video } = scene(current);
    if (held) video.pause(); else play(video);
  } };
}
