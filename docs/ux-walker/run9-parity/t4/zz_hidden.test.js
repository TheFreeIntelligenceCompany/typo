import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Command, Option } from '../index.js';

function prog() {
  const err = [];
  const p = new Command();
  p.exitOverride().configureOutput({
    writeErr: (s) => err.push(s),
    writeOut: () => {},
  });
  return { p, err };
}

test('warns with message', () => {
  const { p, err } = prog();
  p.addOption(
    new Option('-o, --old <v>', 'old thing').deprecated('use --new instead'),
  );
  p.parse(['--old', '5'], { from: 'user' });
  assert.deepEqual(err, [
    "warning: option '-o, --old <v>' is deprecated: use --new instead\n",
  ]);
  assert.equal(p.opts().old, '5');
});

test('warns without message', () => {
  const { p, err } = prog();
  p.addOption(new Option('--flag', 'a flag').deprecated());
  p.parse(['--flag'], { from: 'user' });
  assert.deepEqual(err, ["warning: option '--flag' is deprecated\n"]);
  assert.equal(p.opts().flag, true);
});

test('short flag also warns', () => {
  const { p, err } = prog();
  p.addOption(new Option('-o, --old <v>').deprecated('x'));
  p.parse(['-o', '1'], { from: 'user' });
  assert.equal(err.length, 1);
});

test('no warning when not used, from default, or from env', () => {
  const { p, err } = prog();
  process.env.HIDDEN_DEPR_ENV = 'fromenv';
  p.addOption(new Option('--a <v>').default('d').deprecated('m'));
  p.addOption(new Option('--b <v>').env('HIDDEN_DEPR_ENV').deprecated('m'));
  p.addOption(new Option('--c').deprecated('m'));
  p.parse([], { from: 'user' });
  delete process.env.HIDDEN_DEPR_ENV;
  assert.deepEqual(err, []);
  assert.equal(p.opts().a, 'd');
  assert.equal(p.opts().b, 'fromenv');
});

test('once per option per parse call, again on the next parse', () => {
  const { p, err } = prog();
  p.addOption(new Option('--x <v>').deprecated());
  p.addOption(new Option('--y').deprecated('why'));
  p.parse(['--x', '1', '--x', '2', '--y', '--y'], { from: 'user' });
  assert.equal(err.length, 2);
  assert.equal(p.opts().x, '2');
  p.parse(['--x', '3'], { from: 'user' });
  assert.equal(err.length, 3);
  assert.equal(err[2], "warning: option '--x <v>' is deprecated\n");
});

test('parseAsync warns too', async () => {
  const { p, err } = prog();
  p.addOption(new Option('--z').deprecated('zz'));
  await p.parseAsync(['--z'], { from: 'user' });
  assert.deepEqual(err, ["warning: option '--z' is deprecated: zz\n"]);
});

test('negated option', () => {
  const { p, err } = prog();
  p.addOption(new Option('--no-color').deprecated('nc'));
  p.parse(['--no-color'], { from: 'user' });
  assert.deepEqual(err, ["warning: option '--no-color' is deprecated: nc\n"]);
  assert.equal(p.opts().color, false);
});

test('subcommand option uses the subcommand output and warns before action runs', () => {
  const { p, err } = prog();
  const subErr = [];
  const sub = p.command('run');
  sub.exitOverride().configureOutput({
    writeErr: (s) => subErr.push(s),
    writeOut: () => {},
  });
  let seenAtAction;
  sub.addOption(new Option('--old').deprecated('m'));
  sub.action(() => {
    seenAtAction = subErr.length;
  });
  p.parse(['run', '--old'], { from: 'user' });
  assert.equal(seenAtAction, 1);
  assert.deepEqual(subErr, ["warning: option '--old' is deprecated: m\n"]);
  assert.deepEqual(err, []);
});

test('properties and chaining', () => {
  const o = new Option('--q');
  assert.equal(o.isDeprecated, false);
  assert.equal(o.deprecationMessage, undefined);
  assert.equal(o.deprecated('m'), o);
  assert.equal(o.isDeprecated, true);
  assert.equal(o.deprecationMessage, 'm');
  const o2 = new Option('--r').deprecated();
  assert.equal(o2.isDeprecated, true);
  assert.equal(o2.deprecationMessage, undefined);
});

test('help text', () => {
  const p = new Command().name('prog');
  p.configureHelp({ helpWidth: 100 });
  p.addOption(new Option('--a', 'plain a').deprecated());
  p.addOption(new Option('--b <v>', 'b with default').default(1).deprecated('m'));
  p.addOption(new Option('--c'));
  p.addOption(new Option('--d').deprecated());
  p.addOption(new Option('--e', 'normal').default(true));
  const help = p.helpInformation();
  assert.match(help, /--a\s+plain a \(deprecated\)\n/);
  assert.match(help, /--b <v>\s+b with default \(deprecated, default: 1\)\n/);
  assert.match(help, /--d\s+\(deprecated\)\n/);
  assert.match(help, /--c\s*\n/);
  assert.match(help, /--e\s+normal \(default: true\)\n/);
});
