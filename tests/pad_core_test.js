const test = require('node:test');
const assert = require('node:assert');
const P = require('../assets/pad.js');

test('pad2/timeLabel/dateLabel/secLabel', () => {
  assert.equal(P.pad2(5), '05');
  assert.equal(P.pad2(12), '12');
  const d = new Date(2026, 11, 28, 9, 5, 7);
  assert.equal(P.timeLabel(d), '09:05');
  assert.equal(P.secLabel(d), '07');
  assert.equal(P.dateLabel(d), '12月28日 周一');
});
test('wmoEmoji: 0/云/雨/雪/雷', () => {
  assert.equal(P.wmoEmoji(0), '☀️');
  assert.equal(P.wmoEmoji(3), '☁️');
  assert.equal(P.wmoEmoji(61), '🌧');
  assert.equal(P.wmoEmoji(95), '⛈');
});
test('weatherText: 从 open-meteo 响应拼出天气行', () => {
  const w = {
    current_weather: { temperature: 5.4, weathercode: 0 },
    daily: { temperature_2m_min: [-2.2, -3.4], temperature_2m_max: [6.1, 4.2], weather_code: [0, 3] }
  };
  const s = P.weatherText(w);
  assert.ok(s.indexOf('☀️') === 0 && s.indexOf('5°') > 0, s);
  assert.ok(s.indexOf('今天 -2~6°') > 0, s);
  assert.ok(s.indexOf('明天 -3~4°') > 0, s);
  assert.equal(P.weatherText(null), '');
  assert.equal(P.weatherText({}), '');
});
test('pickShard: 按 n 加权、空数组返回 null', () => {
  const sh = [{ s: 'a', n: 1 }, { s: 'b', n: 3 }];
  assert.equal(P.pickShard(sh, () => 0).s, 'a');
  assert.equal(P.pickShard(sh, () => 0.2).s, 'a');
  assert.equal(P.pickShard(sh, () => 0.5).s, 'b');
  assert.equal(P.pickShard(sh, () => 0.99).s, 'b');
  assert.equal(P.pickShard([], () => 0.5), null);
});
test('shuffleIdx: 是 0..n-1 的排列', () => {
  let seed = 1; const rnd = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };
  const a = P.shuffleIdx(10, rnd);
  assert.deepEqual(a.slice().sort((x, y) => x - y), [0,1,2,3,4,5,6,7,8,9]);
  assert.deepEqual(P.shuffleIdx(0, rnd), []);
});
