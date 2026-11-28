// Minimal vitest-compatible harness for running the pinned Pi 1.0.0
// session-manager suites inside both public extension SDKs.
type TestCase = { name: string; fn: () => void | Promise<void>; skip: boolean };
type Suite = {
    name: string;
    tests: TestCase[];
    suites: Suite[];
    before: Array<() => void | Promise<void>>;
    after: Array<() => void | Promise<void>>;
};
type Result = { name: string; status: "passed" | "failed" | "skipped"; error?: string; durationMs: number };

const root: Suite = { name: "", tests: [], suites: [], before: [], after: [] };
const stack: Suite[] = [root];
const skippedTitles = new Set<string>();

/** Titles whose upstream assertions require a non-public ("exported for testing") helper. */
export function skipTests(titles: string[]): void {
    for (const title of titles) skippedTitles.add(title);
}

export function describe(name: string, fn: () => void): void {
    const suite: Suite = { name, tests: [], suites: [], before: [], after: [] };
    stack[stack.length - 1].suites.push(suite);
    stack.push(suite);
    try {
        fn();
    } finally {
        stack.pop();
    }
}

function formatCase(template: string, args: unknown[]): string {
    let index = 0;
    return template.replace(/%[sdifjo%]/g, (token) => {
        if (token === "%%") return "%";
        const value = args[index++];
        if (token === "%j") return JSON.stringify(value);
        if (token === "%d" || token === "%i") return String(Number(value));
        return String(value);
    });
}

function addTest(name: string, fn: () => void | Promise<void>, forceSkip = false): void {
    stack[stack.length - 1].tests.push({
        name,
        fn,
        skip: forceSkip || skippedTitles.has(name),
    });
}

export function it(name: string, fn: () => void | Promise<void>): void {
    addTest(name, fn);
}

type EachFunction = (name: string, fn: (...args: any[]) => void | Promise<void>) => void;

it.each = (cases: unknown[][]): EachFunction => {
    return (name, fn) => {
        for (const args of cases) {
            addTest(formatCase(name, args), () => fn(...args));
        }
    };
};

it.skip = (name: string, fn: () => void | Promise<void>): void => {
    addTest(name, fn, true);
};

export const test = it;

export function beforeEach(fn: () => void | Promise<void>): void {
    stack[stack.length - 1].before.push(fn);
}

export function afterEach(fn: () => void | Promise<void>): void {
    stack[stack.length - 1].after.push(fn);
}

class AssertionError extends Error {}

function format(value: unknown): string {
    if (typeof value === "string") return JSON.stringify(value);
    if (typeof value === "function") return value.name || "<function>";
    try {
        return JSON.stringify(value, (_key, item) => (typeof item === "bigint" ? `${item}n` : item));
    } catch {
        return String(value);
    }
}

function deepEqual(left: unknown, right: unknown): boolean {
    if (Object.is(left, right)) return true;
    if (left instanceof Date && right instanceof Date) return left.getTime() === right.getTime();
    if (left instanceof RegExp && right instanceof RegExp) return String(left) === String(right);
    if (left instanceof Set || right instanceof Set) {
        if (!(left instanceof Set) || !(right instanceof Set) || left.size !== right.size) return false;
        return [...left].every((item) => [...right].some((candidate) => deepEqual(item, candidate)));
    }
    if (left instanceof Map || right instanceof Map) {
        if (!(left instanceof Map) || !(right instanceof Map) || left.size !== right.size) return false;
        return [...left].every(([key, value]) => right.has(key) && deepEqual(value, right.get(key)));
    }
    if (Array.isArray(left) || Array.isArray(right)) {
        if (!Array.isArray(left) || !Array.isArray(right) || left.length !== right.length) return false;
        return left.every((item, index) => deepEqual(item, right[index]));
    }
    if (left && right && typeof left === "object" && typeof right === "object") {
        const leftRecord = left as Record<string, unknown>;
        const rightRecord = right as Record<string, unknown>;
        const leftKeys = Object.keys(leftRecord);
        const rightKeys = Object.keys(rightRecord);
        if (leftKeys.length !== rightKeys.length) return false;
        return leftKeys.every((key) => Object.prototype.hasOwnProperty.call(rightRecord, key) && deepEqual(leftRecord[key], rightRecord[key]));
    }
    return false;
}

function matches(received: unknown, expected: unknown, mode: "equal" | "matchObject"): boolean {
    if (expected && typeof expected === "object" && "__matcher" in expected) {
        return (expected as { test: (value: unknown) => boolean }).test(received);
    }
    if (mode === "matchObject" && expected && typeof expected === "object" && !Array.isArray(expected)) {
        if (!received || typeof received !== "object") return false;
        const receivedRecord = received as Record<string, unknown>;
        return Object.entries(expected as Record<string, unknown>).every(([key, value]) => matches(receivedRecord[key], value, "matchObject"));
    }
    if (expected instanceof Set || received instanceof Set) return deepEqual(received, expected);
    if (expected instanceof Map || received instanceof Map) return deepEqual(received, expected);
    if (Array.isArray(expected)) {
        if (!Array.isArray(received) || received.length !== expected.length) return false;
        return expected.every((item, index) => matches(received[index], item, mode));
    }
    if (expected && typeof expected === "object") {
        if (!received || typeof received !== "object") return false;
        const receivedRecord = received as Record<string, unknown>;
        const expectedRecord = expected as Record<string, unknown>;
        if (mode === "equal" && Object.keys(receivedRecord).length !== Object.keys(expectedRecord).length) return false;
        return Object.entries(expectedRecord).every(([key, value]) => matches(receivedRecord[key], value, mode));
    }
    return Object.is(received, expected);
}

function objectContaining(expected: Record<string, unknown>) {
    return {__matcher: true, test: (received: unknown) => matches(received, expected, "matchObject")};
}

function arrayContaining(expected: unknown[]) {
    return {
        __matcher: true,
        test: (received: unknown) =>
            Array.isArray(received) &&
            expected.every((item) => received.some((candidate) => matches(candidate, item, "matchObject"))),
    };
}

function stringContaining(expected: string) {
    return {__matcher: true, test: (received: unknown) => typeof received === "string" && received.includes(expected)};
}

function throwMatcher(received: unknown, expected: unknown): void {
    let thrown: unknown;
    let didThrow = false;
    try {
        (received as () => void)();
    } catch (error) {
        didThrow = true;
        thrown = error;
    }
    if (!didThrow) throw new AssertionError("expected function to throw");
    assertThrown(thrown, expected);
}

function assertThrown(thrown: unknown, expected: unknown): void {
    if (typeof expected === "function") {
        if (!(thrown instanceof (expected as new (...args: never[]) => Error))) {
            throw new AssertionError(`expected thrown ${format(thrown)} to be instance of ${(expected as Function).name}`);
        }
    } else if (typeof expected === "string") {
        const message = thrown instanceof Error ? thrown.message : String(thrown);
        if (!message.includes(expected)) throw new AssertionError(`expected ${format(message)} to contain ${format(expected)}`);
    } else if (expected && typeof expected === "object") {
        if (!matches(thrown, expected, "matchObject")) {
            throw new AssertionError(`expected thrown ${format(thrown)} to match object ${format(expected)}`);
        }
    }
}

function buildExpectation(received: unknown, inverted = false) {
    const assert = (condition: boolean, message: string) => {
        if (inverted ? condition : !condition) throw new AssertionError(inverted ? `not: ${message}` : message);
    };
    const expectation = {
        toEqual(expected: unknown) {
            assert(matches(received, expected, "equal"), `expected ${format(received)} to equal ${format(expected)}`);
        },
        toMatchObject(expected: unknown) {
            assert(matches(received, expected, "matchObject"), `expected ${format(received)} to match object ${format(expected)}`);
        },
        toBe(expected: unknown) {
            assert(Object.is(received, expected), `expected ${format(received)} to be ${format(expected)}`);
        },
        toBeDefined() {
            assert(received !== undefined, "expected value to be defined");
        },
        toBeUndefined() {
            assert(received === undefined, `expected ${format(received)} to be undefined`);
        },
        toBeNull() {
            assert(received === null, `expected ${format(received)} to be null`);
        },
        toBeTruthy() {
            assert(Boolean(received), `expected ${format(received)} to be truthy`);
        },
        toBeFalsy() {
            assert(!received, `expected ${format(received)} to be falsy`);
        },
        toBeGreaterThan(expected: number) {
            assert(typeof received === "number" && received > expected, `expected ${format(received)} to be > ${expected}`);
        },
        toBeLessThan(expected: number) {
            assert(typeof received === "number" && received < expected, `expected ${format(received)} to be < ${expected}`);
        },
        toBeInstanceOf(expected: new (...args: never[]) => unknown) {
            assert(received instanceof expected, `expected ${format(received)} to be instance of ${expected.name}`);
        },
        toHaveLength(length: number) {
            const actual = (received as { length?: number }).length;
            assert(actual === length, `expected length ${actual} to be ${length}`);
        },
        toContain(expected: unknown) {
            const present = typeof received === "string"
                ? received.includes(String(expected))
                : Array.isArray(received) && received.some((item) => deepEqual(item, expected));
            assert(present, `expected ${format(received)} to contain ${format(expected)}`);
        },
        toContainEqual(expected: unknown) {
            assert(Array.isArray(received) && received.some((item) => deepEqual(item, expected)),
                `expected ${format(received)} to contain equal ${format(expected)}`);
        },
        toThrow(expected?: unknown) {
            throwMatcher(received, expected);
        },
        toHaveBeenCalledWith(...expected: unknown[]) {
            const calls = (received as { calls?: unknown[][] }).calls ?? [];
            assert(calls.some((args) => deepEqual(args, expected)), `expected spy to have been called with ${format(expected)}`);
        },
        toHaveBeenCalled() {
            const calls = (received as { calls?: unknown[][] }).calls ?? [];
            assert(calls.length > 0, "expected spy to have been called");
        },
    };
    const rejects = {
        async toThrow(expected?: unknown) {
            let thrown: unknown;
            let didThrow = false;
            try {
                await (received as Promise<unknown>);
            } catch (error) {
                didThrow = true;
                thrown = error;
            }
            if (!didThrow) throw new AssertionError("expected promise to reject");
            assertThrown(thrown, expected);
        },
        async toMatchObject(expected: unknown) {
            let thrown: unknown;
            let didThrow = false;
            try {
                await (received as Promise<unknown>);
            } catch (error) {
                didThrow = true;
                thrown = error;
            }
            if (!didThrow) throw new AssertionError("expected promise to reject");
            if (!matches(thrown, expected, "matchObject")) {
                throw new AssertionError(`expected rejection ${format(thrown)} to match object ${format(expected)}`);
            }
        },
    };
    const result = Object.assign(expectation, {rejects});
    Object.defineProperty(result, "not", {
        get: () => buildExpectation(received, !inverted),
    });
    return result;
}

type Expectation = ReturnType<typeof buildExpectation> & {
    objectContaining?: unknown;
    arrayContaining?: unknown;
    stringContaining?: unknown;
};

export function expect(received: unknown): Expectation {
    return buildExpectation(received);
}
expect.objectContaining = objectContaining;
expect.arrayContaining = arrayContaining;
expect.stringContaining = stringContaining;

type Spy = ((...args: unknown[]) => unknown) & {
    calls: unknown[][];
    mockImplementation(fn: (...args: unknown[]) => unknown): Spy;
    mockRestore(): void;
};

export const vi = {
    spyOn(object: Record<string, unknown>, method: string): Spy {
        const original = object[method];
        let implementation: ((...args: unknown[]) => unknown) | undefined;
        const spy = ((...args: unknown[]) => {
            spy.calls.push(args);
            return implementation ? implementation(...args) : undefined;
        }) as Spy;
        spy.calls = [];
        spy.mockImplementation = (fn) => {
            implementation = fn;
            return spy;
        };
        spy.mockRestore = () => {
            object[method] = original;
        };
        object[method] = spy;
        return spy;
    },
};

async function walk(
    suite: Suite,
    prefix: string,
    inheritedBefore: Array<() => void | Promise<void>>,
    inheritedAfter: Array<() => void | Promise<void>>,
    results: Result[],
): Promise<void> {
    const fullPrefix = prefix ? `${prefix} > ${suite.name}` : suite.name;
    const before = [...inheritedBefore, ...suite.before];
    const after = [...suite.after, ...inheritedAfter];
    for (const test of suite.tests) {
        const name = fullPrefix ? `${fullPrefix} > ${test.name}` : test.name;
        const started = Date.now();
        if (test.skip) {
            results.push({name, status: "skipped", durationMs: 0});
            continue;
        }
        try {
            for (const hook of before) await hook();
            await test.fn();
            results.push({name, status: "passed", durationMs: Date.now() - started});
        } catch (error) {
            results.push({
                name,
                status: "failed",
                error: error instanceof Error ? `${error.message}\n${error.stack ?? ""}` : String(error),
                durationMs: Date.now() - started,
            });
        } finally {
            for (const hook of after) await hook();
        }
    }
    for (const child of suite.suites) await walk(child, fullPrefix, before, after, results);
}

export async function run(): Promise<{tests: Result[]}> {
    const results: Result[] = [];
    await walk(root, "", [], [], results);
    return {tests: results};
}
