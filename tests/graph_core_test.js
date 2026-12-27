const test = require('node:test');
const assert = require('node:assert');
const A = require('../assets/app.js');

test('relKey: 规范化为 min,max', () => {
  assert.equal(A.relKey(3, 1), '1,3');
  assert.equal(A.relKey(1, 3), '1,3');
});
test('parseRels: 中文/引号 JSONL → map，坏行跳过', () => {
  const m = A.parseRels('{"a":1,"b":3,"rel":"他说\\"你好\\""}\n{"a":2,"b":4,"rel":"父女"}\nbad\n{"a":5,"b":6,"rel":""}\n');
  assert.equal(m['1,3'], '他说"你好"');
  assert.equal(m['2,4'], '父女');
  assert.equal(Object.keys(m).length, 2);
});
test('segDist: 点到线段（不是直线）距离', () => {
  assert.equal(A.segDist(50, 3, 0, 0, 100, 0), 3);
  assert.equal(A.segDist(50, 40, 0, 0, 100, 0), 40);
  assert.equal(A.segDist(-10, 0, 0, 0, 100, 0), 10);
});
test('pickEdge: 容差内选最近边，否则 -1', () => {
  const edges = [{a:1,b:2,c:5},{a:1,b:3,c:2}];
  const pos = {1:{x:0,y:0},2:{x:100,y:0},3:{x:0,y:100}};
  assert.equal(A.pickEdge(edges, pos, 50, 4, 8), 0);
  assert.equal(A.pickEdge(edges, pos, 50, 50, 8), -1);
});

test('reachable: 直接+间接关联；孤立点只含自己；空选返回空', () => {
  const edges = [{a:1,b:2},{a:2,b:3},{a:4,b:5}];
  assert.deepEqual([...A.reachable([1], edges)].sort(), [1,2,3]);
  assert.deepEqual([...A.reachable([4], edges)].sort(), [4,5]);
  assert.deepEqual([...A.reachable([6], edges)].sort(), [6]);
  assert.deepEqual([...A.reachable([], edges)].sort(), []);
});

test('reachable: maxDepth 限制层数（2 度 = 直接 + 间接一层）', () => {
  const edges = [{a:1,b:2},{a:2,b:3},{a:3,b:7},{a:1,b:4,}];
  assert.deepEqual([...A.reachable([1], edges, 1)].sort(), [1,2,4]);
  assert.deepEqual([...A.reachable([1], edges, 2)].sort(), [1,2,3,4]);
  assert.deepEqual([...A.reachable([1], edges, 3)].sort(), [1,2,3,4,7]);
  assert.deepEqual([...A.reachable([1], edges)].sort(), [1,2,3,4,7]);
});
