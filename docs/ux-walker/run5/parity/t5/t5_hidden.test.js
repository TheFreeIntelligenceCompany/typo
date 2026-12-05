const test = require('node:test');
const assert = require('node:assert');
const { parse, humanize } = require('../src');
test('humanize basic', () => {
  assert.strictEqual(humanize(0), '0s');
  assert.strictEqual(humanize(45000), '45s');
  assert.strictEqual(humanize(5400000), '1h 30m');
  assert.strictEqual(humanize(183600000 + 1000), '2d 3h 1s');
  assert.strictEqual(humanize(999), '0s');
  assert.strictEqual(humanize(86400000), '1d');
  assert.strictEqual(humanize(3661999), '1h 1m 1s');
});
test('humanize invalid', () => {
  for (const bad of [-1, NaN, Infinity, '5', null]) assert.throws(() => humanize(bad), RangeError);
});
test('roundtrip', () => assert.strictEqual(parse(humanize(5400000)), 5400000));
test('parse still works', () => assert.strictEqual(parse('2h'), 7200000));
