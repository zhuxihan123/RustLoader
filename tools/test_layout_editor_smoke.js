const fs = require('fs');
const path = require('path');
const file = path.join(__dirname, 'layout-editor.html');
const source = fs.readFileSync(file, 'utf8');
const html = source.match(/<script>([\s\S]*?)<\/script>/)[1];

function mkEl(id) {
  const el = {
    id, style: {}, dataset: {}, children: [], classList: { add(){}, remove(){}, toggle(){}, contains(){ return false; } },
    textContent: '', innerHTML: '', value: '', checked: false,
    appendChild(c) { this.children.push(c); return c; },
    append(...c) { this.children.push(...c); },
    insertBefore(c) { this.children.push(c); return c; },
    prepend(...c) { this.children.unshift(...c); },
    removeChild(c) {}, remove() {}, addEventListener() {}, setAttribute() {}, getAttribute() { return null; },
    querySelector() { return mkEl('q'); }, querySelectorAll() { return []; },
    getBoundingClientRect() { return { left: 0, top: 0, width: 100, height: 100 }; },
    focus() {}, blur() {},
  };
  return el;
}

global.document = {
  getElementById(id) { return mkEl(id); },
  createElement(t) { return mkEl(t); },
  addEventListener() {},
  querySelectorAll() { return []; },
  querySelector() { return mkEl('q'); },
  body: mkEl('body'),
};
global.window = { addEventListener() {}, devicePixelRatio: 1 };
global.requestAnimationFrame = (fn) => fn(0);

try {
  new Function(html)();
  console.log('script ran without throwing');
} catch (e) {
  console.log('THREW:', e && e.message);
  console.log((e && e.stack || '').split('\n').slice(0, 5).join('\n'));
}
