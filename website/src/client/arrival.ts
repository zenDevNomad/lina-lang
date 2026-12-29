/** Calls `begin` once, when enough of the element is on the screen. */
export function arrival(element: Element, threshold: number, begin: () => void) {
  new IntersectionObserver((entries,observer) => {
    if (!entries.at(-1)!.isIntersecting) return;
    observer.disconnect();
    begin();
  },{threshold}).observe(element);
}
