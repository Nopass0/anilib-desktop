// The owned guest Settings navigation. Never scroll or click using DOM APIs:
// the caller sends real CDP mouse input after the visible hit-test succeeds.
export const navigationSelectors = Object.freeze({
  page:'main#page', nav:'main#page .settings > nav.settings-nav[aria-label="Разделы настроек"]',
  storage:'main#page .settings > nav.settings-nav > a[href="#s-store"]',
  appearance:'main#page .settings > nav.settings-nav > a[href="#s-look"]',
  storageHeading:'main#page .settings > #s-store + section.glass.panel > .section-head > h2',
  storageSlider:'main#page .settings > #s-store + section.glass.panel input[type="range"][aria-label="Автоочистка"]',
  appearanceHeading:'main#page .settings > #s-look + section.glass.panel > .section-head > h2',
});

export function sampleNavigation(selectors) {
  const one = selector => {
    const nodes = document.querySelectorAll(selector);
    return nodes.length === 1 ? nodes[0] : null;
  };
  const page=one(selectors.page), nav=one(selectors.nav);
  if (!page || !nav || location.hash.split('?')[0] !== '#/settings' ||
      document.querySelector('.onb-backdrop[aria-modal="true"],.splash:not(.hide),[role="dialog"][aria-modal="true"]')) return null;
  const p=page.getBoundingClientRect();
  const clip={left:p.left+page.clientLeft, top:p.top+page.clientTop,
    right:Math.min(p.left+page.clientLeft+page.clientWidth,window.innerWidth),
    bottom:Math.min(p.top+page.clientTop+page.clientHeight,window.innerHeight)};
  const hit = (element, label) => {
    if (!element || (typeof label==='string' && element.textContent.trim()!==label) ||
        (label instanceof RegExp && !label.test(element.textContent.trim())) ||
        !page.contains(element) || getComputedStyle(element).visibility!=='visible') return null;
    const r=element.getBoundingClientRect();
    const x=r.left+r.width/2, y=r.top+r.height/2;
    if (!(r.width>0 && r.height>0 && r.left>=clip.left && r.right<=clip.right &&
          r.top>=clip.top && r.bottom<=clip.bottom && element.contains(document.elementFromPoint(x,y)))) return null;
    return {x,y};
  };
  const select = (selector, label) => {
    const e=one(selector); return e && nav.contains(e) ? hit(e,label) : null;
  };
  return {scrollTop:page.scrollTop,scrollLeft:page.scrollLeft,
    storage:select(selectors.storage,'Хранилище'),appearance:select(selectors.appearance,'Оформление'),
    storageHeading:!!hit(one(selectors.storageHeading),'Хранилище и уведомления'),
    storageSlider:!!hit(one(selectors.storageSlider),null),
    appearanceHeading:!!hit(one(selectors.appearanceHeading),/^Оформление \(\d+ тем\)$/)};
}

export function visibleNavigationPoint(sample, key) {
  const point=sample?.[key];
  return (key==='storage' || key==='appearance') && point &&
    Number.isFinite(point.x) && Number.isFinite(point.y) && sample.scrollLeft===0 ? point : null;
}
export function storageArrived(value, previousScroll) {
  return Number.isFinite(value?.scrollTop) && Number.isFinite(previousScroll) &&
    value.scrollTop>previousScroll && value.scrollLeft===0 && value.storageHeading===true &&
    value.storageSlider===true;
}
export function appearanceReturned(value, storageScroll) {
  return Number.isFinite(value?.scrollTop) && Number.isFinite(storageScroll) &&
    value.scrollTop<storageScroll && value.scrollLeft===0 && value.appearanceHeading===true;
}
