// Test-only adapter for the pinned package-command-paths suite.
//
// handlePackageCommand() is the direct entry point used by the self-update
// cases. Keep it wired to the same shim as main().
import { main } from "./main.ts";

export async function handlePackageCommand(args: string[]): Promise<boolean> {
	await main(args);
	return true;
}
