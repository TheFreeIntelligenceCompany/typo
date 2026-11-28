// Recording wrapper around the pinned `packages/tui/src/keys.ts`.
import { rec } from "../record.mjs";

const implementation = process.env.PI_UPSTREAM_KEYS;
if (!implementation) throw new Error("PI_UPSTREAM_KEYS is required");
const { matchesKey: impl } = await import(implementation);

export function matchesKey(data: string, keyId: string): boolean {
	const result = impl(data, keyId);
	rec({ op: "matchesKey", args: [data, keyId], result });
	return result;
}
