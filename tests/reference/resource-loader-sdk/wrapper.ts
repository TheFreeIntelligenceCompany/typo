import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
    createSyntheticSourceInfo,
    DefaultPackageManager,
    DefaultResourceLoader,
    ExtensionRunner,
    loadProjectContextFiles,
    SettingsManager,
} from "@earendil-works/pi-coding-agent";
import { run } from "./work/harness.ts";

// Introspect the SDK objects that the pinned suite imports. This records that
// loader state is owned by the live host exports rather than a fixture copy.
async function probeHost() {
    const root = mkdtempSync(join(tmpdir(), "rl-host-probe-"));
    const project = join(root, "project");
    const agent = join(root, "agent");
    const invalidPackage = join(root, "invalid-package");
    mkdirSync(project, { recursive: true });
    mkdirSync(agent, { recursive: true });
    mkdirSync(join(invalidPackage, "extensions"), { recursive: true });
    writeFileSync(join(invalidPackage, "package.json"), "{");
    writeFileSync(join(invalidPackage, "extensions", "bad.ts"), "export default function() {}\n");
    try {
        const loader = new DefaultResourceLoader({ cwd: project, agentDir: agent });
        const settingsManager = SettingsManager.inMemory({ packages: [invalidPackage] });
        const invalidLoader = new DefaultResourceLoader({ cwd: project, agentDir: agent, settingsManager });
        let errorName;
        try {
            await invalidLoader.reload();
        } catch (error) {
            errorName = error instanceof Error ? error.constructor.name : typeof error;
        }
        const synthetic = createSyntheticSourceInfo("/probe/file", { source: "custom" });
        return {
            exports: {
                DefaultPackageManager: typeof DefaultPackageManager === "function",
                DefaultResourceLoader: typeof DefaultResourceLoader === "function",
                ExtensionRunner: typeof ExtensionRunner === "function",
                loadProjectContextFiles: typeof loadProjectContextFiles === "function",
                SettingsManager: typeof SettingsManager === "function",
                createSyntheticSourceInfo: typeof createSyntheticSourceInfo === "function",
            },
            settingsManagerIsHostClass: loader.settingsManager.constructor === SettingsManager,
            settingsManagerInstance: loader.settingsManager instanceof SettingsManager,
            packageManagerIsHostClass: loader.packageManager.constructor === DefaultPackageManager,
            packageManagerInstance: loader.packageManager instanceof DefaultPackageManager,
            packageManagerSharesLoaderSettingsManager:
                loader.packageManager.settingsManager === loader.settingsManager,
            projectTrustedByDefault: loader.settingsManager.isProjectTrusted(),
            malformedManifestError: errorName,
            syntheticSourceInfo: {
                path: synthetic.path,
                source: synthetic.source,
                scope: synthetic.scope,
                origin: synthetic.origin,
            },
        };
    } finally {
        rmSync(root, { recursive: true, force: true });
    }
}

export default function (pi: any) {
    pi.registerCommand("rl-suite", {
        description: "Run the pinned resource-loader SDK suite",
        handler: async () => {
            const reportPath = process.env.PI_RL_REPORT;
            try {
                const provenance = await probeHost();
                await import("./work/suite.ts");
                const report = await run();
                writeFileSync(reportPath, JSON.stringify({ ...report, provenance }, null, 2));
            } catch (error) {
                writeFileSync(reportPath, JSON.stringify({
                    fatal: error instanceof Error ? `${error.message}\n${error.stack ?? ""}` : String(error),
                }, null, 2));
            }
        },
    });
}
