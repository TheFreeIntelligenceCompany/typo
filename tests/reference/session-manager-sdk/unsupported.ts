// The pinned suites import two helpers that Pi exports from its internal
// session-manager module but that the public package entry point does not
// export. Tests that need them are skipped by the harness; these throw if a
// skip list is ever wrong.
const MESSAGE = "requirement is not exported by the public @earendil-works/pi-coding-agent SDK";

export function loadEntriesFromFile(_file: string): never {
    throw new Error(`loadEntriesFromFile ${MESSAGE}`);
}

export function findMostRecentSession(_dir: string, _cwd?: string): never {
    throw new Error(`findMostRecentSession ${MESSAGE}`);
}
