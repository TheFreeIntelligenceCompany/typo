#!/usr/bin/env python3
"""Compare faux-provider lifetime, deferred and string-boundary behavior in both hosts."""
import json
from pathlib import Path
import runpy
import sys

execute = runpy.run_path(str(Path(__file__).with_name("faux-provider-suite.py")))["execute"]
probe = r"""
import { writeFileSync } from 'node:fs';
import {
    complete, createFauxCore, fauxAssistantMessage, fauxProvider, fauxText, fauxToolCall,
    getApiProvider, registerFauxProvider, stream,
} from '@earendil-works/pi-ai/compat';

const answer = message => message.content?.[0]?.text ?? message.errorMessage;
const withoutTimestamp = message => {
    const {timestamp, ...rest} = message;
    return rest;
};
const normalizedHandle = handle => ({...handle, id: handle?.id?.replace(/:.*/, ':<id>')});
const context = {messages: []};
const out = {};
const run = async (name, body) => {
    try { out[name] = await body(); }
    catch (error) { out[name] = {error: error instanceof Error ? error.message : String(error)}; }
};

await run('heldOnResponse', async () => {
    const registration = registerFauxProvider({api: 'probe-held'});
    registration.setResponses([fauxAssistantMessage('first'), fauxAssistantMessage('second')]);
    let release;
    const held = stream(registration.getModel(), context, {
        onResponse: () => new Promise(resolve => { release = resolve; }),
    });
    const reserved = [registration.state.callCount, registration.getPendingResponseCount()];
    const second = answer(await complete(registration.getModel(), context));
    const whileHeld = [registration.state.callCount, registration.getPendingResponseCount()];
    release();
    const first = answer(await held.result());
    registration.unregister();
    return {reserved, whileHeld, second, first};
});

await run('rejectingOnResponse', async () => {
    const registration = registerFauxProvider({api: 'probe-reject'});
    registration.setResponses([fauxAssistantMessage('first')]);
    const rejected = await stream(registration.getModel(), context, {
        onResponse() { throw new Error('denied'); },
    }).result();
    const after = [registration.state.callCount, registration.getPendingResponseCount()];
    const later = answer(await complete(registration.getModel(), context));
    registration.unregister();
    return {message: answer(rejected), stopReason: rejected.stopReason, after, later};
});

await run('parallelStreams', async () => {
    const registration = registerFauxProvider({api: 'probe-parallel'});
    registration.setResponses([
        fauxAssistantMessage('one'), fauxAssistantMessage('two'), fauxAssistantMessage('three'),
    ]);
    const answers = (await Promise.all([
        complete(registration.getModel(), context),
        complete(registration.getModel(), context),
        complete(registration.getModel(), context),
    ])).map(answer);
    const state = [registration.state.callCount, registration.getPendingResponseCount()];
    registration.unregister();
    return {answers, state};
});

await run('unregisterRetainsCapturedCore', async () => {
    const registration = registerFauxProvider({api: 'probe-inflight'});
    const captured = getApiProvider('probe-inflight');
    registration.setResponses([fauxAssistantMessage('inflight'), fauxAssistantMessage('captured')]);
    const inflight = stream(registration.getModel(), context, {});
    registration.unregister();
    const first = answer(await inflight.result());
    const second = answer(await captured.stream(registration.getModel(), context, {}).result());
    return {first, second, pending: registration.getPendingResponseCount()};
});

await run('sameApiReplacement', async () => {
    const first = registerFauxProvider({api: 'probe-replace'});
    const capturedFirst = getApiProvider('probe-replace');
    first.setResponses([fauxAssistantMessage('old')]);
    const second = registerFauxProvider({api: 'probe-replace'});
    second.setResponses([fauxAssistantMessage('new'), fauxAssistantMessage('new-2')]);
    first.unregister();
    const replacement = answer(await complete(second.getModel(), context));
    const captured = answer(await capturedFirst.stream(first.getModel(), context, {}).result());
    const state = [first.state.callCount, second.state.callCount,
        first.getPendingResponseCount(), second.getPendingResponseCount()];
    second.unregister();
    return {replacement, captured, state};
});

await run('cancelDuringPreparation', async () => {
    const registration = registerFauxProvider({api: 'probe-prepare'});
    let started;
    const startedPromise = new Promise(resolve => { started = resolve; });
    let release;
    const releasePromise = new Promise(resolve => { release = resolve; });
    registration.setResponses([async () => {
        started();
        await releasePromise;
        return fauxAssistantMessage('late');
    }]);
    const controller = new AbortController();
    const pending = stream(registration.getModel(), context, {signal: controller.signal});
    await startedPromise;
    controller.abort();
    release();
    const result = await pending.result();
    registration.unregister();
    return {stopReason: result.stopReason, errorMessage: result.errorMessage, content: result.content};
});

for (const variant of ['explicitAbort', 'preAbortedSignal', 'abortDuringFirstBlock']) {
    await run(variant, async () => {
        const registration = registerFauxProvider({
            api: 'probe-' + variant, tokenSize: {min: 1, max: 1}, tokensPerSecond: 50,
        });
        const message = fauxAssistantMessage('abcdefgh');
        message.content.push({type: 'text', text: 'ijklmnop'});
        if (variant === 'explicitAbort') {
            Object.assign(message, {stopReason: 'aborted', errorMessage: 'custom', timestamp: 123});
        }
        registration.setResponses([message]);
        const controller = new AbortController();
        if (variant === 'preAbortedSignal') controller.abort();
        const original = Math.random;
        let draws = 0;
        try {
            Math.random = () => { draws++; return 0.5; };
            const response = stream(registration.getModel(), context, {signal: controller.signal});
            let last;
            for await (const event of response) {
                last = event;
                if (variant === 'abortDuringFirstBlock' && event.type === 'text_delta') controller.abort();
            }
            const result = await response.result();
            return {
                draws, reason: result.stopReason, error: result.errorMessage,
                fixedTimestamp: result.timestamp === 123, same: last.error === result,
                content: result.content.map(part => part.text), eventKeys: Object.keys(last).sort(),
            };
        } finally {
            Math.random = original;
            registration.unregister();
        }
    });
}

await run('factoryAndStreamDisposal', async () => {
    const registration = registerFauxProvider({api: 'probe-dispose'});
    let called = 0;
    registration.setResponses([() => { called++; return fauxAssistantMessage('dropped'); }]);
    registration.setResponses([]);
    const exhausted = answer(await complete(registration.getModel(), context));
    registration.setResponses([() => { called++; return fauxAssistantMessage('kept'); }]);
    const kept = answer(await complete(registration.getModel(), context));
    const controller = new AbortController();
    controller.abort();
    const aborted = await stream(registration.getModel(), context, {
        signal: controller.signal,
        onResponse() { registration.setResponses([fauxAssistantMessage('after-abort')]); },
    }).result();
    const afterAbort = answer(await complete(registration.getModel(), context));
    const result = {
        called, exhausted, kept, aborted: aborted.stopReason,
        afterAbort, pending: registration.getPendingResponseCount(),
    };
    registration.unregister();
    return result;
});

await run('nonfixedChunkSizes', async () => {
    const text = 'abcdefghijklmnopqrstuvwxyz0123456789';
    const sequence = [0, 0.999999, 0.5, 0, 0.25, 0.75, 0, 0.999999, 0.5];
    const original = Math.random;
    const cases = [
        {name: 'range', tokenSize: {min: 1, max: 3}},
        {name: 'inverted', tokenSize: {min: 5, max: 2}},
        {name: 'zeroMin', tokenSize: {min: 0, max: 2}},
        {name: 'fixed', tokenSize: {min: 3, max: 3}},
        {name: 'fixedShort', tokenSize: {min: 2, max: 2}},
        {name: 'fractional', tokenSize: {min: 1.5, max: 2.5}},
        {name: 'fixedFractional', tokenSize: {min: 2.5, max: 2.5}},
    ];
    const rows = [];
    try {
        for (const {name, tokenSize} of cases) {
            const registration = registerFauxProvider({
                api: 'probe-chunks-' + name, tokenSize, tokensPerSecond: 0,
            });
            const content = name === 'fixedShort' ? 'abcdefghijklmn' : text;
            registration.setResponses([fauxAssistantMessage(content)]);
            let draws = 0;
            Math.random = () => sequence[draws++ % sequence.length];
            const lengths = [];
            for await (const event of stream(registration.getModel(), context, {}))
                if (event.type === 'text_delta') lengths.push(event.delta.length);
            Math.random = original;
            const min = Math.max(1, Math.min(tokenSize.min, tokenSize.max));
            const max = Math.max(min, tokenSize.max);
            // Replay splitStringByTokenSize: token draw, four units per token,
            // then JS slice truncation at both ends.
            const replay = [];
            let index = 0;
            let replayDraws = 0;
            while (index < content.length) {
                const size = min + Math.floor(
                    sequence[replayDraws++ % sequence.length] * (max - min + 1));
                const charSize = Math.max(1, size * 4);
                const start = Math.trunc(index);
                const end = Math.min(Math.trunc(index + charSize), content.length);
                replay.push(end - start);
                index += charSize;
            }
            registration.unregister();
            rows.push({
                name, lengths, replay, draws,
                matchesReplay: JSON.stringify(lengths) === JSON.stringify(replay),
            });
        }
    } finally {
        Math.random = original;
    }
    // Separate runs with fresh draws: every run must partition the whole text
    // inside the configured bounds, and different runs must draw differently.
    const registration = registerFauxProvider({
        api: 'probe-chunk-runs', tokenSize: {min: 1, max: 3}, tokensPerSecond: 0,
    });
    const message = fauxAssistantMessage(text);
    const runs = [];
    for (let attempt = 0; attempt < 20
        && new Set(runs.map(run => JSON.stringify(run))).size < 2; attempt++) {
        registration.setResponses([message]);
        const lengths = [];
        for await (const event of stream(registration.getModel(), context, {}))
            if (event.type === 'text_delta') lengths.push(event.delta.length);
        runs.push(lengths);
    }
    registration.unregister();
    const sizes = runs.flat();
    return {
        rows,
        separateRuns: {
            ranAtLeastTwice: runs.length >= 2,
            everyRunCompletes: runs.every(run => run.reduce((a, b) => a + b, 0) === text.length),
            everyChunkWithinBounds: sizes.every(size => size >= 4 && size <= 12),
            everyTailWithinBounds: runs.every(run => run.at(-1) <= 12),
            partitionsVary: new Set(runs.map(run => JSON.stringify(run))).size > 1,
        },
    };
});

await run('utf16Boundaries', async () => {
    const registration = registerFauxProvider({
        api: 'probe-utf16', tokenSize: {min: 1, max: 1}, tokensPerSecond: 0,
    });
    const text = 'abcdefg\u{1F600}hijklmnop';
    const arguments_ = {text};
    registration.setResponses([
        fauxAssistantMessage([fauxText(text), fauxToolCall('echo', arguments_, {id: 'tool-utf16'})],
            {stopReason: 'toolUse'}),
    ]);
    const events = [];
    for await (const event of stream(registration.getModel(), context, {})) events.push(event);
    registration.unregister();
    const typed = type => events.filter(event => event.type === type);
    const textDeltas = typed('text_delta');
    const toolDeltas = typed('toolcall_delta');
    const textStart = typed('text_start')[0];
    const toolStart = typed('toolcall_start')[0];
    const textEnd = typed('text_end')[0];
    const toolEnd = typed('toolcall_end')[0];
    const done = typed('done')[0];
    const partials = events.filter(event => event.partial);
    return {
        textDeltas: textDeltas.map(event => event.delta),
        toolDeltas: toolDeltas.map(event => event.delta),
        textJoined: textDeltas.map(event => event.delta).join(''),
        toolJoined: toolDeltas.map(event => event.delta).join(''),
        toolExpected: JSON.stringify(arguments_),
        // Shallow {...partial} snapshots: distinct envelopes, one shared
        // content array and block per block, a fresh array per block, and
        // shared usage including the done message.
        partialsDistinct: new Set(partials.map(event => event.partial)).size === partials.length,
        textHeaderShared: textDeltas.every(event =>
            event.partial.content[0] === textStart.partial.content[0])
            && textEnd.partial.content[0] === textStart.partial.content[0],
        toolHeaderShared: toolDeltas.every(event =>
            event.partial.content[1] === toolStart.partial.content[1])
            && toolEnd.partial.content[1] === toolStart.partial.content[1],
        blockArraysDistinct: textStart.partial.content !== toolStart.partial.content,
        earlierArrayUnaffected: textStart.partial.content.length === 1,
        retainedTextFinal: textDeltas.every(event => event.partial.content[0].text === text),
        usageSharedWithDone: partials.every(event => event.partial.usage === done.message.usage),
        doneBlocksSeparate: done.message.content[0] !== textStart.partial.content[0],
        toolLink: {
            headerIsToolCall: toolEnd.partial.content[1] === toolEnd.toolCall,
            toolCallIsMessageBlock: toolEnd.toolCall === done.message.content[1],
            headerArgumentsIsMessageArguments:
                toolEnd.partial.content[1].arguments === done.message.content[1].arguments,
        },
    };
});

await run('partialSnapshotTiming', async () => {
    const text = 'abcdefgh';
    const registration = registerFauxProvider({
        api: 'probe-timing', tokenSize: {min: 1, max: 1}, tokensPerSecond: 200,
    });
    registration.setResponses([fauxAssistantMessage([fauxText(text)])]);
    const result = stream(registration.getModel(), context, {});
    const events = [];
    let capture;
    for await (const event of result) {
        events.push(event);
        if (capture === undefined && event.type === 'text_delta') {
            capture = {
                sync: event.partial.content[0].text,
                shallow: {...event.partial},
                deep: structuredClone(event.partial),
            };
            // Deterministic gate: hold the consumer until the producer ends.
            await result.result();
        }
    }
    const first = events.find(event => event.type === 'text_delta');
    const done = events.find(event => event.type === 'done');
    const paced = {
        syncAtCapture: capture.sync,
        syncIsPrefix: text.startsWith(capture.sync),
        shallowAfterFinish: capture.shallow.content[0].text,
        deepAfterFinish: capture.deep.content[0].text,
        retainedAfterFinish: first.partial.content[0].text,
        finalText: done.message.content[0].text,
        allDeltasFinal: events.filter(event => event.type === 'text_delta')
            .every(event => event.partial.content[0].text === text),
    };

    // Eager producer: finish the stream before reading any event.
    registration.setResponses([fauxAssistantMessage([fauxText(text)])]);
    const eager = stream(registration.getModel(), context, {});
    await eager.result();
    const eagerEvents = [];
    for await (const event of eager) eagerEvents.push(event);
    registration.unregister();
    const eagerFirst = eagerEvents.find(event => event.type === 'text_delta');
    const eagerDone = eagerEvents.find(event => event.type === 'done');
    return {
        paced,
        eager: {
            readAfterFinish: eagerFirst.partial.content[0].text,
            retainedAfterFinish: eagerFirst.partial.content[0].text,
            finalText: eagerDone.message.content[0].text,
            allDeltasFinal: eagerEvents.filter(event => event.type === 'text_delta')
                .every(event => event.partial.content[0].text === text),
        },
    };
});

await run('toolJsonEscaping', async () => {
    const registration = registerFauxProvider({
        api: 'probe-json', tokenSize: {min: 1, max: 1}, tokensPerSecond: 0,
    });
    const arguments_ = {
        slash: 'a/b', newline: 'line\nbreak', tab: '\t', quote: '"',
        backslash: '\\', unicode: 'caf\u00e9\u{1F600}', control: '\u0001',
        float: 1.5, boolean: true, nothing: null, array: [1, 'x'],
    };
    registration.setResponses([
        fauxAssistantMessage([fauxToolCall('echo', arguments_, {id: 'tool-json'})],
            {stopReason: 'toolUse'}),
    ]);
    const deltas = [];
    let ended;
    const result = await stream(registration.getModel(), context, {});
    for await (const event of result) {
        if (event.type === 'toolcall_delta') deltas.push(event.delta);
        if (event.type === 'toolcall_end') ended = event.toolCall.arguments;
    }
    registration.unregister();
    return {
        joined: deltas.join(''),
        expected: JSON.stringify(arguments_),
        ended,
        usage: withoutTimestamp(await result.result()).usage,
    };
});

await run('deferredFetchAndCancel', async () => {
    const faux = fauxProvider({
        api: 'probe-deferred', deferred: {pendingFetches: 1, pollAfterMs: 25}, tokensPerSecond: 0,
    });
    const model = faux.getModel();
    faux.setResponses([fauxAssistantMessage('ready')]);
    const initial = await faux.provider.stream(model, context, {deferred: true}).result();
    const handle = initial.deferred;
    const beforeFirst = faux.state.deferredFetchCount;
    const firstPending = faux.provider.fetchDeferred(model, handle, {});
    const duringFirst = faux.state.deferredFetchCount;
    const first = await firstPending.result();
    const second = await faux.provider.fetchDeferred(model, handle, {}).result();
    const third = await faux.provider.fetchDeferred(model, handle, {}).result();
    const unknown = await faux.provider.fetchDeferred(model, {...handle, id: 'missing'}).result();

    faux.setResponses([fauxAssistantMessage('cancelled')]);
    const cancelInitial = await faux.provider.stream(model, context, {deferred: true}).result();
    const cancelHandle = cancelInitial.deferred;
    let cancelResponse = false;
    await faux.provider.cancelDeferred(model, cancelHandle, {
        onResponse() { cancelResponse = true; },
    });
    const cancelled = await faux.provider.fetchDeferred(model, cancelHandle, {}).result();
    const afterAll = faux.state.deferredFetchCount;
    return {
        initial: {
            stopReason: initial.stopReason,
            content: initial.content,
            handle: normalizedHandle(handle),
        },
        counts: [beforeFirst, duringFirst, afterAll],
        cancelResponse,
        first: {
            stopReason: first.stopReason,
            content: first.content,
            deferred: normalizedHandle(first.deferred),
        },
        second: {
            text: answer(second),
            usage: withoutTimestamp(second).usage,
            deferredPresent: second.deferred !== undefined,
        },
        third: {
            text: answer(third),
            usage: withoutTimestamp(third).usage,
            deferredPresent: third.deferred !== undefined,
        },
        unknown: answer(unknown).replace('missing', '<missing>'),
        cancelled: answer(cancelled).replace(cancelHandle.id, '<id>'),
        cancelledHandles: faux.state.cancelledDeferred.map(normalizedHandle),
    };
});

await run('providerDispatch', async () => {
    const faux = fauxProvider({api: 'probe-dispatch'});
    const foreign = {id: 'foreign', api: 'other-api', provider: 'other-provider'};
    const events = [];
    for await (const event of faux.provider.stream(foreign, context, {})) events.push(event);
    const fetch = await faux.provider.fetchDeferred(foreign, {id: 'missing'}, {}).result();
    let cancelError;
    try {
        await faux.provider.cancelDeferred(foreign, {id: 'missing'}, {});
    } catch (error) {
        cancelError = error.message;
    }
    return {
        types: events.map(event => event.type),
        reason: events[0].reason,
        message: withoutTimestamp(events[0].error),
        fetch: withoutTimestamp(fetch),
        cancelError,
    };
});

await run('publicExports', async () => {
    const core = createFauxCore({api: 'probe-core'});
    core.setResponses([fauxAssistantMessage('core')]);
    const coreResult = answer(await core.stream(core.getModel(), context, {}).result());
    const faux = fauxProvider({api: 'probe-provider'});
    const providerModel = faux.provider.getModels()[0];
    faux.setResponses([fauxAssistantMessage('provider')]);
    const providerResult = answer(await faux.provider.stream(providerModel, context, {}).result());
    const registration = registerFauxProvider({api: 'probe-shape'});
    const shapes = {
        createFauxCore: typeof createFauxCore,
        fauxProvider: typeof fauxProvider,
        coreKeys: Object.keys(core),
        providerKeys: Object.keys(faux.provider),
        handleKeys: Object.keys(faux),
        registrationKeys: Object.keys(registration),
        providerModels: faux.provider.getModels().length,
        allModels: faux.provider.getAllModels().length,
        auth: await faux.provider.auth.apiKey.resolve(),
        sameModel: faux.getModel() === providerModel,
        fetchDeferred: [
            typeof faux.provider.fetchDeferred,
            typeof faux.provider.cancelDeferred,
        ],
        coreResult,
        providerResult,
    };
    registration.unregister();
    return shapes;
});

writeFileSync(process.env.PI_FAUX_RESULTS, JSON.stringify(out));
export default () => {};
"""

def compare(expected, actual, path=()):
    differences = []
    if isinstance(expected, dict) and isinstance(actual, dict):
        for key in sorted(set(expected) | set(actual)):
            child = path + (key,)
            if key not in expected or key not in actual:
                differences.append({"path": list(child), "expected": expected.get(key),
                                    "actual": actual.get(key)})
            else:
                differences.extend(compare(expected[key], actual[key], child))
    elif isinstance(expected, list) and isinstance(actual, list):
        if len(expected) != len(actual):
            differences.append({"path": list(path), "expected": expected, "actual": actual})
        else:
            for index, (left, right) in enumerate(zip(expected, actual)):
                differences.extend(compare(left, right, path + (index,)))
    elif expected != actual:
        differences.append({"path": list(path), "expected": expected, "actual": actual})
    return differences


def main():
    arguments = sys.argv[1:]
    report = None
    if "--report" in arguments:
        index = arguments.index("--report")
        try:
            report = Path(arguments[index + 1])
        except IndexError:
            raise SystemExit("--report requires a path")
        del arguments[index:index + 2]
    if len(arguments) != 2:
        raise SystemExit(
            "usage: faux-provider-observables.py PI_BINARY RUST_BINARY [--report PATH]")
    observations = {}
    for label, filename in (("pi", arguments[0]), ("rust", arguments[1])):
        data, _, process = execute(Path(filename), probe, 30, False)
        observations[label] = data
        if process.returncode != 0:
            raise SystemExit(f"{label} exited {process.returncode}: {process.stderr[-2000:]}")
    differences = compare(observations["pi"], observations["rust"])
    if report is not None:
        report.write_text(json.dumps({
            "pi": observations["pi"],
            "rust": observations["rust"],
            "differences": differences,
        }, indent=2, ensure_ascii=True) + "\n")
    print(json.dumps(observations["rust"], indent=2))
    if differences:
        print("DIFFERENCES:", json.dumps(differences, indent=2), file=sys.stderr)
        raise SystemExit(1)
    print("official Pi and Rust faux observables match")


if __name__ == "__main__":
    main()
