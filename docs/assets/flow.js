// The Flow wave from the app's home screen: drag it from calm to intense.
const box = document.querySelector('.flow'), c = box.querySelector('canvas'), r = box.querySelector('input');
const word = document.getElementById('word'), about = document.getElementById('about');
const FEEL = [[.2, 'Calm', 'for winding down'], [.4, 'Easy', 'for a slow morning'], [.6, 'Steady', 'for getting things done'], [.8, 'Lively', 'for company'], [2, 'Intense', 'for the last mile']];
let shown = .5;
const draw = () => {
  const d = Math.min(2, devicePixelRatio || 1), w = c.width = c.clientWidth * d, h = c.height = c.clientHeight * d;
  const x = c.getContext('2d'), step = 14 * d, n = Math.ceil(w / step);
  for (let i = 0; i < n; i++) {
    const f = i / (n - 1), a = Math.sin(i * .55) * .5 + .5, b = Math.sin(i * 2.3) * .5 + .5;
    const tall = (.07 + .16 * a) * (1 - f) + (.34 + .62 * (.3 * a + .7 * b)) * f;
    const near = Math.exp(-(((f - shown) / .1) ** 2));
    x.fillStyle = near > .62 ? `rgb(255,${Math.round(255 * near)},${Math.round(255 * near)})` : `rgba(229,23,31,${.3 + near})`;
    x.beginPath(); x.roundRect(i * step + step * .24, h / 2 - tall * h / 2, step * .5, tall * h, step * .25); x.fill();
  }
};
const say = () => { const f = FEEL.find((e) => r.value / 100 < e[0]); word.textContent = f[1]; about.textContent = `Music ${f[2]}. Drag the wave.`; r.setAttribute('aria-valuetext', f[1]); };
r.addEventListener('input', () => { shown = r.value / 100; say(); draw(); });
addEventListener('resize', draw);
say(); draw();
