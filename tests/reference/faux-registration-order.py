#!/usr/bin/env python3
"""Compare observable lifetime and synchronous queue effects of SDK faux registrations."""
import json
from pathlib import Path
import runpy
import sys

execute = runpy.run_path(str(Path(__file__).with_name("faux-provider-suite.py")))["execute"]
probe = r"""
import { writeFileSync } from 'node:fs';
import { registerFauxProvider, fauxAssistantMessage, stream, complete } from '@earendil-works/pi-ai/compat';
const make = (api) => registerFauxProvider({api});
const answer = m => m.content?.[0]?.text ?? m.errorMessage;
const ctx = {messages: []};
const r = make('fixture-order');
r.setResponses([fauxAssistantMessage('first')]);
const streaming = stream(r.getModel(), ctx, {
    onResponse() { r.setResponses([fauxAssistantMessage('second')]); },
});
const synchronous = [r.state.callCount, r.getPendingResponseCount()];
const completed = answer(await streaming.result());
const later = answer(await complete(r.getModel(), ctx));
const next = make('fixture-order');
next.setResponses([fauxAssistantMessage('replacement')]);
r.unregister();
const replacement = answer(await complete(next.getModel(), ctx));
next.unregister();
writeFileSync(process.env.PI_FAUX_RESULTS, JSON.stringify({synchronous, completed, later, replacement}));
export default () => {};
"""

expected = {"synchronous": [1, 0], "completed": "first", "later": "second", "replacement": "replacement"}
failed = False
for filename in sys.argv[1:]:
    data, _, process = execute(Path(filename), probe, 30, False)
    print(Path(filename).name, json.dumps(data))
    failed |= process.returncode != 0 or data != expected
sys.exit(int(failed))
