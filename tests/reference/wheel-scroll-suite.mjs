// Adapter shim for packages/tui/test/wheel-scroll.test.ts.
//
// `run-node-suite.mjs --shim` resolves the suite's import of
// `../src/wheel-scroll.ts` to a generated module bound to this shim. The
// original test body and assertions run unchanged: on the Pi pass against the
// pinned TypeScript class, on the Rust pass against recorded answers from
// `src/wheel_scroll.rs`.
//
// `WheelScrollAccelerator` is stateful, so every instance is kept alive here
// and addressed by a numeric handle. Calls are replayed by position as well as
// by input, which preserves the gesture timer, direction, average gap and
// fractional carry across `new` / `setLines` / `next`.

export const targets = [
	{ specifier: "../src/wheel-scroll.ts", exports: ["WheelScrollAccelerator"] },
];

export function bind(state, index, real) {
	const instances = [];
	const call = (op, args, run) => state.phase === "pi"
		? state.call(op, args, run)
		: state.call(op, args, null);
	return {
		WheelScrollAccelerator: class WheelScrollAccelerator {
			#handle;

			constructor(lines = "auto", accelerate) {
				this.#handle = call("new", [lines, accelerate ?? null], () => {
					instances.push(new real.WheelScrollAccelerator(lines, accelerate));
					return instances.length - 1;
				});
			}

			setLines(lines) {
				return call("setLines", [this.#handle, lines], () =>
					instances[this.#handle].setLines(lines) ?? null);
			}

			next(direction, now) {
				return call("next", [this.#handle, direction, now], () =>
					instances[this.#handle].next(direction, now));
			}
		},
	};
}
