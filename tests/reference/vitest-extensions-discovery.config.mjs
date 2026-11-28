// Plain object: this file is loaded by the pinned upstream Vitest, so it must
// not import packages from the Rust worktree.
export default {
    root: process.env.PI_EXTENSIONS_SUITE_ROOT,
    test: {
        globals: true,
        environment: "node",
        testTimeout: 30000,
        env: { PI_OFFLINE: "1" },
        silent: "passed-only",
    },
    resolve: {
        alias: [
            {
                find: /^\.\.\/src\/core\/extensions\/loader\.ts$/,
                replacement: process.env.PI_EXTENSIONS_SHIM,
            },
        ],
    },
};
