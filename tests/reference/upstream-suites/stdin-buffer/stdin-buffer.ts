// Recording subclass of the pinned `packages/tui/src/stdin-buffer.ts`.
// The implementation is loaded from the built upstream checkout (read-only) so
// the original test bodies run unchanged against Pi's code.
import { rec } from "../record.mjs";

const implementation = process.env.PI_UPSTREAM_STDIN_BUFFER;
if (!implementation) throw new Error("PI_UPSTREAM_STDIN_BUFFER is required");
const { StdinBuffer: Impl } = await import(implementation);

function encode(data: unknown): unknown {
	if (typeof data === "string") return data;
	if (data && typeof data === "object" && "type" in data && data.type === "Buffer") {
		return { buffer: Buffer.from(data).toString("base64") };
	}
	return String(data);
}

export class StdinBuffer extends Impl {
	constructor(options: any = {}) {
		super(options);
		rec({ op: "construct", options });
		this.on("data", (sequence: string) => rec({ op: "event", kind: "data", data: sequence }));
		this.on("paste", (sequence: string) => rec({ op: "event", kind: "paste", data: sequence }));
	}

	process(data: any): void {
		rec({ op: "process", args: [encode(data)] });
		super.process(data);
	}

	getBuffer(): string {
		const result = super.getBuffer();
		rec({ op: "getBuffer", result });
		return result;
	}

	flush(): string[] {
		const result = super.flush();
		rec({ op: "flush", result });
		return result;
	}

	clear(): void {
		rec({ op: "clear" });
		super.clear();
	}

	destroy(): void {
		rec({ op: "destroy" });
		super.destroy();
	}
}
