// Test-only stand-ins for host-owned objects the resource loader passes through.
export class AuthStorage {
    static create(_path?: string): AuthStorage {
        return new AuthStorage();
    }
}

export class SessionManager {
    static inMemory(): SessionManager {
        return new SessionManager();
    }
}

export async function createModelRegistry(_authStorage: AuthStorage): Promise<Record<string, never>> {
    return {};
}
