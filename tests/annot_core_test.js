const test = require('node:test');
const assert = require('node:assert');
const A = require('../assets/app.js');

test('validateUser: trim 后非空才有效', () => {
  assert.equal(A.validateUser(''), false);
  assert.equal(A.validateUser('   '), false);
  assert.equal(A.validateUser(' 测试用户 '), true);
});

test('plus1Toggle: 加/去/追加', () => {
  let r = A.plus1Toggle([], 'alice');
  assert.deepEqual(r, { list: ['alice'], active: true });
  r = A.plus1Toggle(['alice'], 'alice');
  assert.deepEqual(r, { list: [], active: false });
  r = A.plus1Toggle(['bob'], 'carol');
  assert.deepEqual(r, { list: ['bob', 'carol'], active: true });
});

test('fmtTime: ISO → 本地友好', () => {
  assert.equal(A.fmtTime('2026-12-14T12:25:38+08:00'), '2026-12-14 12:25');
  assert.equal(A.fmtTime('2026-12-14T12:25:38+0800'), '2026-12-14 12:25');
  assert.equal(A.fmtTime(''), '');
});

test('fmtTime: 非 ISO 一律返回空（挡住 XSS 载荷）', () => {
  assert.equal(A.fmtTime('<img src=x onerror=alert(1)>'), '');
  assert.equal(A.fmtTime('1999/01/01'), '');
});

test('playNext: 顺序循环 / 任意 order 循环 / 单项 / 不在 order 里', () => {
  assert.equal(A.playNext([0,1,2], 0), 1);
  assert.equal(A.playNext([0,1,2], 2), 0);
  assert.equal(A.playNext([2,0,1], 2), 0);
  assert.equal(A.playNext([2,0,1], 0), 1);
  assert.equal(A.playNext([5], 5), 5);
  assert.equal(A.playNext([2,0,1], 9), 2);
  assert.equal(A.playNext([], 3), 3);
});
test('shuffleOrder: 是 0..n-1 的排列（确定性随机源）', () => {
  let seed = 1; const rnd = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };
  const a = A.shuffleOrder(10, rnd);
  assert.equal(a.length, 10);
  assert.deepEqual([...a].sort((x, y) => x - y), [0,1,2,3,4,5,6,7,8,9]);
  assert.deepEqual(A.shuffleOrder(0, rnd), []);
});
