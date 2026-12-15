// The same Binjgb release as Chromatic CLI 1.2.1. The Mac app and the
// headless checks both call this API against the compiled ROM.
function createCore(module, rom) {
    const ptr = module._malloc(rom.length);
    if (!ptr) throw new Error("Unable to allocate the cartridge");
    module.HEAPU8.set(rom, ptr);
    const emulator = module._emulator_new_simple(ptr, rom.length, 44100, 4096, 0);
    if (!emulator) {
        module._free(ptr);
        throw new Error("Binjgb could not open the cartridge");
    }
    // Binjgb reads JOYP through this callback even with rewind disabled.
    const pad = module._joypad_new();
    module._emulator_set_default_joypad_callback(emulator, pad);
    const buttons = new Set(["up", "down", "left", "right", "start", "select", "A", "B"]);
    const untilTicks = 4;
    return {
        frame() {
            const until = module._emulator_get_ticks_f64(emulator) + 70224;
            // The core can also return early on VBlank or a full audio buffer.
            for (let n = 0; n < 16; n++) {
                if (module._emulator_run_until_f64(emulator, until) & untilTicks) return;
            }
            throw new Error("Emulator stalled");
        },
        pixels() {
            return new Uint8ClampedArray(module.HEAPU8.buffer,
                module._get_frame_buffer_ptr(emulator), 160 * 144 * 4);
        },
        button(name, down) {
            if (!buttons.has(name)) throw new Error("Invalid Game Boy button");
            module["_set_joyp_" + name](emulator, down ? 1 : 0);
        },
        read(address) { return module._emulator_read_mem(emulator, address) & 255; },
        write(address, value) { module._emulator_write_mem(emulator, address, value & 255); },
        close() {
            module._joypad_delete(pad);
            module._emulator_delete(emulator);
            module._free(ptr);
        },
    };
}

if (typeof module !== "undefined") module.exports = { createCore };
