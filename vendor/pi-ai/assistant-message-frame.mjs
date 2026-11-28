// Vendored from earendil-works/pi v1.0.0 (MIT) and promplate/partial-json
// v0.1.7 (MIT); generated verbatim by scripts/vendor-assistant-message-frame.sh.
// Do not edit by hand.
//
// This is the upstream assistant-message frame encoder and reducer, the exact
// implementation behind the public @earendil-works/pi-ai exports:
//   - packages/ai/src/utils/assistant-message-frame.ts
//     sha256 e3db9eb5fb4a56f6c45b43ff6a5ef87347c8c19f28b0cbdf389b1ddf1928a6e9
//   - packages/ai/src/utils/json-parse.ts (parseStreamingJson dependency)
//     sha256 828440b19a64773f696ced9461166913ddaddd8479697fbde32d3f298872b153
//   - partial-json 0.1.7 dist/index.js, dist/options.js
//     sha256 23f750aa1170c830b7ef180135852317886cc58ce7d2597e5eeee044539072c7,
//            779b2aded6d4e2ec6171ea9d5d5d97551e8c3258b6e78a01d2e9fc6235865b36
//
// The bundle keeps esbuild's CommonJS interop helpers inside an IIFE so they
// cannot collide with the surrounding extension-host module, and exports the
// two public frame APIs on __PI_ASSISTANT_MESSAGE_FRAMES__. The extension host
// reads those exports directly; this file has no imports, spawns no process
// and keeps no event history of its own.
//
// Licenses: vendor/pi-ai/LICENSE (Pi), vendor/pi-ai/LICENSE.partial-json.
"use strict";
var __PI_ASSISTANT_MESSAGE_FRAMES__ = (() => {
  var __create = Object.create;
  var __defProp = Object.defineProperty;
  var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __getProtoOf = Object.getPrototypeOf;
  var __hasOwnProp = Object.prototype.hasOwnProperty;
  var __commonJS = (cb, mod) => function __require() {
    try {
      return mod || (0, cb[__getOwnPropNames(cb)[0]])((mod = { exports: {} }).exports, mod), mod.exports;
    } catch (e) {
      throw mod = 0, e;
    }
  };
  var __export = (target, all) => {
    for (var name in all)
      __defProp(target, name, { get: all[name], enumerable: true });
  };
  var __copyProps = (to, from, except, desc) => {
    if (from && typeof from === "object" || typeof from === "function") {
      for (let key of __getOwnPropNames(from))
        if (!__hasOwnProp.call(to, key) && key !== except)
          __defProp(to, key, { get: () => from[key], enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable });
    }
    return to;
  };
  var __toESM = (mod, isNodeMode, target) => (target = mod != null ? __create(__getProtoOf(mod)) : {}, __copyProps(
    // If the importer is in node compatibility mode or this is not an ESM
    // file that has been converted to a CommonJS file using a Babel-
    // compatible transform (i.e. "__esModule" has not been set), then set
    // "default" to the CommonJS "module.exports" for node compatibility.
    isNodeMode || !mod || !mod.__esModule ? __defProp(target, "default", { value: mod, enumerable: true }) : target,
    mod
  ));
  var __toCommonJS = (mod) => __copyProps(__defProp({}, "__esModule", { value: true }), mod);

  // ../../../../../private/tmp/pi-v100-tag-current/node_modules/partial-json/dist/options.js
  var require_options = __commonJS({
    "../../../../../private/tmp/pi-v100-tag-current/node_modules/partial-json/dist/options.js"(exports) {
      "use strict";
      Object.defineProperty(exports, "__esModule", { value: true });
      exports.Allow = exports.ALL = exports.COLLECTION = exports.ATOM = exports.SPECIAL = exports.INF = exports._INFINITY = exports.INFINITY = exports.NAN = exports.BOOL = exports.NULL = exports.OBJ = exports.ARR = exports.NUM = exports.STR = void 0;
      exports.STR = 1;
      exports.NUM = 2;
      exports.ARR = 4;
      exports.OBJ = 8;
      exports.NULL = 16;
      exports.BOOL = 32;
      exports.NAN = 64;
      exports.INFINITY = 128;
      exports._INFINITY = 256;
      exports.INF = exports.INFINITY | exports._INFINITY;
      exports.SPECIAL = exports.NULL | exports.BOOL | exports.INF | exports.NAN;
      exports.ATOM = exports.STR | exports.NUM | exports.SPECIAL;
      exports.COLLECTION = exports.ARR | exports.OBJ;
      exports.ALL = exports.ATOM | exports.COLLECTION;
      exports.Allow = { STR: exports.STR, NUM: exports.NUM, ARR: exports.ARR, OBJ: exports.OBJ, NULL: exports.NULL, BOOL: exports.BOOL, NAN: exports.NAN, INFINITY: exports.INFINITY, _INFINITY: exports._INFINITY, INF: exports.INF, SPECIAL: exports.SPECIAL, ATOM: exports.ATOM, COLLECTION: exports.COLLECTION, ALL: exports.ALL };
      exports.default = exports.Allow;
    }
  });

  // ../../../../../private/tmp/pi-v100-tag-current/node_modules/partial-json/dist/index.js
  var require_dist = __commonJS({
    "../../../../../private/tmp/pi-v100-tag-current/node_modules/partial-json/dist/index.js"(exports) {
      "use strict";
      var __createBinding = exports && exports.__createBinding || (Object.create ? (function(o, m, k, k2) {
        if (k2 === void 0) k2 = k;
        var desc = Object.getOwnPropertyDescriptor(m, k);
        if (!desc || ("get" in desc ? !m.__esModule : desc.writable || desc.configurable)) {
          desc = { enumerable: true, get: function() {
            return m[k];
          } };
        }
        Object.defineProperty(o, k2, desc);
      }) : (function(o, m, k, k2) {
        if (k2 === void 0) k2 = k;
        o[k2] = m[k];
      }));
      var __exportStar = exports && exports.__exportStar || function(m, exports2) {
        for (var p in m) if (p !== "default" && !Object.prototype.hasOwnProperty.call(exports2, p)) __createBinding(exports2, m, p);
      };
      Object.defineProperty(exports, "__esModule", { value: true });
      exports.Allow = exports.MalformedJSON = exports.PartialJSON = exports.parseJSON = exports.parse = void 0;
      var options_1 = require_options();
      Object.defineProperty(exports, "Allow", { enumerable: true, get: function() {
        return options_1.Allow;
      } });
      __exportStar(require_options(), exports);
      var PartialJSON = class extends Error {
      };
      exports.PartialJSON = PartialJSON;
      var MalformedJSON = class extends Error {
      };
      exports.MalformedJSON = MalformedJSON;
      function parseJSON(jsonString, allowPartial = options_1.Allow.ALL) {
        if (typeof jsonString !== "string") {
          throw new TypeError(`expecting str, got ${typeof jsonString}`);
        }
        if (!jsonString.trim()) {
          throw new Error(`${jsonString} is empty`);
        }
        return _parseJSON(jsonString.trim(), allowPartial);
      }
      exports.parseJSON = parseJSON;
      var _parseJSON = (jsonString, allow) => {
        const length = jsonString.length;
        let index = 0;
        const markPartialJSON = (msg) => {
          throw new PartialJSON(`${msg} at position ${index}`);
        };
        const throwMalformedError = (msg) => {
          throw new MalformedJSON(`${msg} at position ${index}`);
        };
        const parseAny = () => {
          skipBlank();
          if (index >= length)
            markPartialJSON("Unexpected end of input");
          if (jsonString[index] === '"')
            return parseStr();
          if (jsonString[index] === "{")
            return parseObj();
          if (jsonString[index] === "[")
            return parseArr();
          if (jsonString.substring(index, index + 4) === "null" || options_1.Allow.NULL & allow && length - index < 4 && "null".startsWith(jsonString.substring(index))) {
            index += 4;
            return null;
          }
          if (jsonString.substring(index, index + 4) === "true" || options_1.Allow.BOOL & allow && length - index < 4 && "true".startsWith(jsonString.substring(index))) {
            index += 4;
            return true;
          }
          if (jsonString.substring(index, index + 5) === "false" || options_1.Allow.BOOL & allow && length - index < 5 && "false".startsWith(jsonString.substring(index))) {
            index += 5;
            return false;
          }
          if (jsonString.substring(index, index + 8) === "Infinity" || options_1.Allow.INFINITY & allow && length - index < 8 && "Infinity".startsWith(jsonString.substring(index))) {
            index += 8;
            return Infinity;
          }
          if (jsonString.substring(index, index + 9) === "-Infinity" || options_1.Allow._INFINITY & allow && 1 < length - index && length - index < 9 && "-Infinity".startsWith(jsonString.substring(index))) {
            index += 9;
            return -Infinity;
          }
          if (jsonString.substring(index, index + 3) === "NaN" || options_1.Allow.NAN & allow && length - index < 3 && "NaN".startsWith(jsonString.substring(index))) {
            index += 3;
            return NaN;
          }
          return parseNum();
        };
        const parseStr = () => {
          const start = index;
          let escape = false;
          index++;
          while (index < length && (jsonString[index] !== '"' || escape && jsonString[index - 1] === "\\")) {
            escape = jsonString[index] === "\\" ? !escape : false;
            index++;
          }
          if (jsonString.charAt(index) == '"') {
            try {
              return JSON.parse(jsonString.substring(start, ++index - Number(escape)));
            } catch (e) {
              throwMalformedError(String(e));
            }
          } else if (options_1.Allow.STR & allow) {
            try {
              return JSON.parse(jsonString.substring(start, index - Number(escape)) + '"');
            } catch (e) {
              return JSON.parse(jsonString.substring(start, jsonString.lastIndexOf("\\")) + '"');
            }
          }
          markPartialJSON("Unterminated string literal");
        };
        const parseObj = () => {
          index++;
          skipBlank();
          const obj = {};
          try {
            while (jsonString[index] !== "}") {
              skipBlank();
              if (index >= length && options_1.Allow.OBJ & allow)
                return obj;
              const key = parseStr();
              skipBlank();
              index++;
              try {
                const value = parseAny();
                obj[key] = value;
              } catch (e) {
                if (options_1.Allow.OBJ & allow)
                  return obj;
                else
                  throw e;
              }
              skipBlank();
              if (jsonString[index] === ",")
                index++;
            }
          } catch (e) {
            if (options_1.Allow.OBJ & allow)
              return obj;
            else
              markPartialJSON("Expected '}' at end of object");
          }
          index++;
          return obj;
        };
        const parseArr = () => {
          index++;
          const arr = [];
          try {
            while (jsonString[index] !== "]") {
              arr.push(parseAny());
              skipBlank();
              if (jsonString[index] === ",") {
                index++;
              }
            }
          } catch (e) {
            if (options_1.Allow.ARR & allow) {
              return arr;
            }
            markPartialJSON("Expected ']' at end of array");
          }
          index++;
          return arr;
        };
        const parseNum = () => {
          if (index === 0) {
            if (jsonString === "-")
              throwMalformedError("Not sure what '-' is");
            try {
              return JSON.parse(jsonString);
            } catch (e) {
              if (options_1.Allow.NUM & allow)
                try {
                  return JSON.parse(jsonString.substring(0, jsonString.lastIndexOf("e")));
                } catch (e2) {
                }
              throwMalformedError(String(e));
            }
          }
          const start = index;
          if (jsonString[index] === "-")
            index++;
          while (jsonString[index] && ",]}".indexOf(jsonString[index]) === -1)
            index++;
          if (index == length && !(options_1.Allow.NUM & allow))
            markPartialJSON("Unterminated number literal");
          try {
            return JSON.parse(jsonString.substring(start, index));
          } catch (e) {
            if (jsonString.substring(start, index) === "-")
              markPartialJSON("Not sure what '-' is");
            try {
              return JSON.parse(jsonString.substring(start, jsonString.lastIndexOf("e")));
            } catch (e2) {
              throwMalformedError(String(e2));
            }
          }
        };
        const skipBlank = () => {
          while (index < length && " \n\r	".includes(jsonString[index])) {
            index++;
          }
        };
        return parseAny();
      };
      var parse = parseJSON;
      exports.parse = parse;
    }
  });

  // ../../../../../private/tmp/pi-v100-tag-current/packages/ai/src/utils/assistant-message-frame.ts
  var assistant_message_frame_exports = {};
  __export(assistant_message_frame_exports, {
    AssistantMessageFrameEncoder: () => AssistantMessageFrameEncoder,
    reduceAssistantMessageFrames: () => reduceAssistantMessageFrames
  });

  // ../../../../../private/tmp/pi-v100-tag-current/packages/ai/src/utils/json-parse.ts
  var import_partial_json = __toESM(require_dist(), 1);
  var VALID_JSON_ESCAPES = /* @__PURE__ */ new Set(['"', "\\", "/", "b", "f", "n", "r", "t", "u"]);
  function isControlCharacter(char) {
    const codePoint = char.codePointAt(0);
    return codePoint !== void 0 && codePoint >= 0 && codePoint <= 31;
  }
  function escapeControlCharacter(char) {
    switch (char) {
      case "\b":
        return "\\b";
      case "\f":
        return "\\f";
      case "\n":
        return "\\n";
      case "\r":
        return "\\r";
      case "	":
        return "\\t";
      default:
        return `\\u${char.codePointAt(0)?.toString(16).padStart(4, "0") ?? "0000"}`;
    }
  }
  function repairJson(json) {
    let repaired = "";
    let inString = false;
    for (let index = 0; index < json.length; index++) {
      const char = json[index];
      if (!inString) {
        repaired += char;
        if (char === '"') {
          inString = true;
        }
        continue;
      }
      if (char === '"') {
        repaired += char;
        inString = false;
        continue;
      }
      if (char === "\\") {
        const nextChar = json[index + 1];
        if (nextChar === void 0) {
          repaired += "\\\\";
          continue;
        }
        if (nextChar === "u") {
          const unicodeDigits = json.slice(index + 2, index + 6);
          if (/^[0-9a-fA-F]{4}$/.test(unicodeDigits)) {
            repaired += `\\u${unicodeDigits}`;
            index += 5;
            continue;
          }
        }
        if (VALID_JSON_ESCAPES.has(nextChar)) {
          repaired += `\\${nextChar}`;
          index += 1;
          continue;
        }
        repaired += "\\\\";
        continue;
      }
      repaired += isControlCharacter(char) ? escapeControlCharacter(char) : char;
    }
    return repaired;
  }
  function parseJsonWithRepair(json) {
    try {
      return JSON.parse(json);
    } catch (error) {
      const repairedJson = repairJson(json);
      if (repairedJson !== json) {
        return JSON.parse(repairedJson);
      }
      throw error;
    }
  }
  function parseStreamingJson(partialJson) {
    if (!partialJson || partialJson.trim() === "") {
      return {};
    }
    try {
      return parseJsonWithRepair(partialJson);
    } catch {
      try {
        const result = (0, import_partial_json.parse)(partialJson);
        return result ?? {};
      } catch {
        try {
          const result = (0, import_partial_json.parse)(repairJson(partialJson));
          return result ?? {};
        } catch {
          return {};
        }
      }
    }
  }

  // ../../../../../private/tmp/pi-v100-tag-current/packages/ai/src/utils/assistant-message-frame.ts
  function cloneTextContent(content) {
    return {
      type: "text",
      text: content.text,
      ...content.textSignature === void 0 ? {} : { textSignature: content.textSignature }
    };
  }
  function cloneThinkingContent(content) {
    return {
      type: "thinking",
      thinking: content.thinking,
      ...content.thinkingSignature === void 0 ? {} : { thinkingSignature: content.thinkingSignature },
      ...content.redacted === void 0 ? {} : { redacted: content.redacted }
    };
  }
  function cloneToolCall(toolCall) {
    return {
      type: "toolCall",
      id: toolCall.id,
      name: toolCall.name,
      arguments: structuredClone(toolCall.arguments),
      ...toolCall.thoughtSignature === void 0 ? {} : { thoughtSignature: toolCall.thoughtSignature },
      ...toolCall.namespace === void 0 ? {} : { namespace: toolCall.namespace }
    };
  }
  function cloneStartMessage(message) {
    return {
      role: "assistant",
      content: [],
      api: message.api,
      provider: message.provider,
      model: message.model,
      ...message.responseModel === void 0 ? {} : { responseModel: message.responseModel },
      ...message.responseId === void 0 ? {} : { responseId: message.responseId },
      ...message.providerThinkingLevel === void 0 ? {} : { providerThinkingLevel: message.providerThinkingLevel },
      ...message.diagnostics === void 0 ? {} : { diagnostics: structuredClone(message.diagnostics) },
      usage: structuredClone(message.usage),
      stopReason: "pending",
      timestamp: message.timestamp
    };
  }
  function assertContentIndex(contentIndex) {
    if (!Number.isSafeInteger(contentIndex) || contentIndex < 0) {
      throw new Error(`Invalid assistant message frame contentIndex: ${contentIndex}`);
    }
  }
  function eventBlock(event) {
    assertContentIndex(event.contentIndex);
    const block = event.partial.content[event.contentIndex];
    if (!block) {
      throw new Error(`${event.type} event has no content block at index ${event.contentIndex}`);
    }
    return block;
  }
  function serializedArguments(argumentsValue) {
    const serialized = JSON.stringify(argumentsValue);
    if (serialized === void 0) throw new Error("Tool-call arguments are not JSON-serializable");
    return serialized;
  }
  var EMPTY_PARSED_TOOL_ARGUMENTS = serializedArguments(parseStreamingJson(""));
  function isJsonPrefix(snapshot, current) {
    if (typeof snapshot === "string") return typeof current === "string" && current.startsWith(snapshot);
    if (Array.isArray(snapshot)) {
      return Array.isArray(current) && snapshot.length <= current.length && snapshot.every((value, index) => isJsonPrefix(value, current[index]));
    }
    if (typeof snapshot !== "object" || snapshot === null) return Object.is(snapshot, current);
    if (typeof current !== "object" || current === null || Array.isArray(current)) return false;
    const currentRecord = current;
    return Object.entries(snapshot).every(
      ([key, value]) => Object.hasOwn(currentRecord, key) && isJsonPrefix(value, currentRecord[key])
    );
  }
  var AssistantMessageFrameEncoder = class {
    started = false;
    terminal = false;
    blocks = /* @__PURE__ */ new Map();
    encode(event) {
      if (this.terminal) throw new Error(`Assistant message event ${event.type} follows a terminal event`);
      switch (event.type) {
        case "start":
          if (this.started) throw new Error("Assistant message stream contains more than one start event");
          this.started = true;
          return { type: "start", partial: cloneStartMessage(event.partial) };
        case "done":
          if (!this.started) throw new Error("Assistant message done event appears before start");
          this.terminal = true;
          return void 0;
        case "error":
          this.terminal = true;
          return void 0;
      }
      if (!this.started) throw new Error(`Assistant message ${event.type} event appears before start`);
      switch (event.type) {
        case "text_start": {
          const content = eventBlock(event);
          if (content.type !== "text") {
            throw new Error(`text_start event points to ${content.type} block at index ${event.contentIndex}`);
          }
          this.startBlock(event.contentIndex, {
            kind: "text",
            coveredChars: content.text.length,
            deltaChars: 0
          });
          return { type: "text_start", contentIndex: event.contentIndex, content: cloneTextContent(content) };
        }
        case "text_delta":
          return this.encodeTextDelta(event.contentIndex, event.delta, "text");
        case "text_end": {
          const content = eventBlock(event);
          if (content.type !== "text") {
            throw new Error(`text_end event points to ${content.type} block at index ${event.contentIndex}`);
          }
          this.endBlock(event.contentIndex, "text");
          return {
            type: "text_end",
            contentIndex: event.contentIndex,
            content: event.content,
            ...content.textSignature === void 0 ? {} : { textSignature: content.textSignature }
          };
        }
        case "thinking_start": {
          const content = eventBlock(event);
          if (content.type !== "thinking") {
            throw new Error(`thinking_start event points to ${content.type} block at index ${event.contentIndex}`);
          }
          this.startBlock(event.contentIndex, {
            kind: "thinking",
            coveredChars: content.thinking.length,
            deltaChars: 0
          });
          return {
            type: "thinking_start",
            contentIndex: event.contentIndex,
            content: cloneThinkingContent(content)
          };
        }
        case "thinking_delta":
          return this.encodeTextDelta(event.contentIndex, event.delta, "thinking");
        case "thinking_end": {
          const content = eventBlock(event);
          if (content.type !== "thinking") {
            throw new Error(`thinking_end event points to ${content.type} block at index ${event.contentIndex}`);
          }
          this.endBlock(event.contentIndex, "thinking");
          return {
            type: "thinking_end",
            contentIndex: event.contentIndex,
            content: event.content,
            ...content.thinkingSignature === void 0 ? {} : { thinkingSignature: content.thinkingSignature },
            ...content.redacted === void 0 ? {} : { redacted: content.redacted }
          };
        }
        case "toolcall_start": {
          const content = eventBlock(event);
          if (content.type !== "toolCall") {
            throw new Error(`toolcall_start event points to ${content.type} block at index ${event.contentIndex}`);
          }
          const snapshotArguments = serializedArguments(content.arguments);
          const caughtUp = snapshotArguments === EMPTY_PARSED_TOOL_ARGUMENTS;
          this.startBlock(event.contentIndex, {
            kind: "toolCall",
            caughtUp,
            catchupJson: "",
            snapshotArguments: caughtUp ? "" : snapshotArguments
          });
          return { type: "toolcall_start", contentIndex: event.contentIndex, toolCall: cloneToolCall(content) };
        }
        case "toolcall_delta": {
          const state = this.block(event.contentIndex, "toolCall");
          if (state.kind !== "toolCall") throw new Error("Unreachable tool-call encoder state");
          if (state.caughtUp) {
            return event.delta.length === 0 ? void 0 : { type: "toolcall_delta", contentIndex: event.contentIndex, delta: event.delta };
          }
          state.catchupJson += event.delta;
          const argumentsValue = parseStreamingJson(state.catchupJson);
          if (serializedArguments(argumentsValue) !== state.snapshotArguments) {
            const snapshotArguments = parseStreamingJson(state.snapshotArguments);
            if (!isJsonPrefix(snapshotArguments, argumentsValue)) return void 0;
          }
          state.caughtUp = true;
          state.snapshotArguments = "";
          const json = state.catchupJson;
          state.catchupJson = "";
          return json.length === 0 ? void 0 : { type: "toolcall_checkpoint", contentIndex: event.contentIndex, json };
        }
        case "toolcall_end": {
          const content = eventBlock(event);
          if (content.type !== "toolCall") {
            throw new Error(`toolcall_end event points to ${content.type} block at index ${event.contentIndex}`);
          }
          if (event.toolCall.type !== "toolCall") {
            throw new Error(`toolcall_end event has invalid tool call at index ${event.contentIndex}`);
          }
          this.endBlock(event.contentIndex, "toolCall");
          return {
            type: "toolcall_end",
            contentIndex: event.contentIndex,
            id: event.toolCall.id,
            name: event.toolCall.name,
            arguments: structuredClone(event.toolCall.arguments),
            ...event.toolCall.thoughtSignature === void 0 ? {} : { thoughtSignature: event.toolCall.thoughtSignature },
            ...event.toolCall.namespace === void 0 ? {} : { namespace: event.toolCall.namespace }
          };
        }
      }
    }
    startBlock(contentIndex, state) {
      assertContentIndex(contentIndex);
      if (this.blocks.has(contentIndex)) {
        throw new Error(`Assistant message block ${contentIndex} starts more than once`);
      }
      this.blocks.set(contentIndex, state);
    }
    block(contentIndex, kind) {
      assertContentIndex(contentIndex);
      const state = this.blocks.get(contentIndex);
      if (state === void 0) throw new Error(`Assistant message ${kind} block ${contentIndex} has not started`);
      if (state.kind !== kind) {
        throw new Error(`Assistant message block ${contentIndex} is ${state.kind}, not ${kind}`);
      }
      return state;
    }
    endBlock(contentIndex, kind) {
      this.block(contentIndex, kind);
      this.blocks.delete(contentIndex);
    }
    encodeTextDelta(contentIndex, delta, kind) {
      const state = this.block(contentIndex, kind);
      if (state.kind === "toolCall") throw new Error("Unreachable text encoder state");
      const deltaStart = state.deltaChars;
      state.deltaChars += delta.length;
      const covered = Math.max(0, state.coveredChars - deltaStart);
      if (covered >= delta.length) return void 0;
      const uncovered = covered === 0 ? delta : delta.slice(covered);
      return kind === "text" ? { type: "text_delta", contentIndex, delta: uncovered } : { type: "thinking_delta", contentIndex, delta: uncovered };
    }
  };
  function appendBlock(message, states, contentIndex, block, state) {
    assertContentIndex(contentIndex);
    if (contentIndex !== message.content.length) {
      const reason = contentIndex < message.content.length ? "already exists" : "would leave a gap";
      throw new Error(`Cannot start assistant message block at index ${contentIndex}: ${reason}`);
    }
    message.content.push(structuredClone(block));
    states.set(contentIndex, state);
  }
  function activeBlock(message, states, contentIndex, expectedKind, frameType) {
    assertContentIndex(contentIndex);
    const state = states.get(contentIndex);
    const block = message.content[contentIndex];
    if (!state || !block) {
      throw new Error(`${frameType} frame has no started block at index ${contentIndex}`);
    }
    if (state.kind !== expectedKind || block.type !== expectedKind) {
      throw new Error(
        `${frameType} frame expected ${expectedKind} block at index ${contentIndex}, found ${block.type}`
      );
    }
    if (state.ended) {
      throw new Error(`${frameType} frame follows the end of block at index ${contentIndex}`);
    }
    return { block, state };
  }
  function reduceAssistantMessageFrames(frames) {
    let message;
    let frameBeforeStart;
    const states = /* @__PURE__ */ new Map();
    for (const frame of frames) {
      if (frame.type === "start") {
        if (message) throw new Error("Assistant message frame sequence contains more than one start frame");
        if (frameBeforeStart !== void 0)
          throw new Error(`${frameBeforeStart} frame appears before the start frame`);
        message = structuredClone(frame.partial);
        continue;
      }
      if (!message) {
        frameBeforeStart ??= frame.type;
        continue;
      }
      switch (frame.type) {
        case "text_start":
          if (frame.content.type !== "text") {
            throw new Error(`text_start frame contains ${frame.content.type} content`);
          }
          appendBlock(message, states, frame.contentIndex, frame.content, { kind: "text", ended: false });
          break;
        case "text_delta": {
          const { block } = activeBlock(message, states, frame.contentIndex, "text", frame.type);
          if (block.type !== "text") throw new Error("Unreachable text frame state");
          block.text += frame.delta;
          break;
        }
        case "text_end": {
          const { block, state } = activeBlock(message, states, frame.contentIndex, "text", frame.type);
          if (block.type !== "text") throw new Error("Unreachable text frame state");
          block.text = frame.content;
          delete block.textSignature;
          if (frame.textSignature !== void 0) block.textSignature = frame.textSignature;
          state.ended = true;
          break;
        }
        case "thinking_start":
          if (frame.content.type !== "thinking") {
            throw new Error(`thinking_start frame contains ${frame.content.type} content`);
          }
          appendBlock(message, states, frame.contentIndex, frame.content, {
            kind: "thinking",
            ended: false
          });
          break;
        case "thinking_delta": {
          const { block } = activeBlock(message, states, frame.contentIndex, "thinking", frame.type);
          if (block.type !== "thinking") throw new Error("Unreachable thinking frame state");
          block.thinking += frame.delta;
          break;
        }
        case "thinking_end": {
          const { block, state } = activeBlock(message, states, frame.contentIndex, "thinking", frame.type);
          if (block.type !== "thinking") throw new Error("Unreachable thinking frame state");
          block.thinking = frame.content;
          delete block.thinkingSignature;
          delete block.redacted;
          if (frame.thinkingSignature !== void 0) block.thinkingSignature = frame.thinkingSignature;
          if (frame.redacted !== void 0) block.redacted = frame.redacted;
          state.ended = true;
          break;
        }
        case "toolcall_start":
          if (frame.toolCall.type !== "toolCall") {
            throw new Error(`toolcall_start frame contains ${frame.toolCall.type} content`);
          }
          appendBlock(message, states, frame.contentIndex, frame.toolCall, {
            kind: "toolCall",
            ended: false,
            json: ""
          });
          break;
        case "toolcall_checkpoint": {
          const { block, state } = activeBlock(message, states, frame.contentIndex, "toolCall", frame.type);
          if (block.type !== "toolCall" || state.kind !== "toolCall") {
            throw new Error("Unreachable tool-call checkpoint state");
          }
          state.json = frame.json;
          block.arguments = parseStreamingJson(frame.json);
          break;
        }
        case "toolcall_delta": {
          const { block, state } = activeBlock(message, states, frame.contentIndex, "toolCall", frame.type);
          if (block.type !== "toolCall" || state.kind !== "toolCall") {
            throw new Error("Unreachable tool-call frame state");
          }
          state.json += frame.delta;
          break;
        }
        case "toolcall_end": {
          const { block, state } = activeBlock(message, states, frame.contentIndex, "toolCall", frame.type);
          if (block.type !== "toolCall") throw new Error("Unreachable tool-call frame state");
          block.id = frame.id;
          block.name = frame.name;
          block.arguments = structuredClone(frame.arguments);
          delete block.thoughtSignature;
          delete block.namespace;
          if (frame.thoughtSignature !== void 0) block.thoughtSignature = frame.thoughtSignature;
          if (frame.namespace !== void 0) block.namespace = frame.namespace;
          state.ended = true;
          break;
        }
      }
    }
    if (!message) return void 0;
    for (const [contentIndex, state] of states) {
      if (state.kind !== "toolCall" || state.ended || state.json.length === 0) continue;
      const block = message.content[contentIndex];
      if (block?.type !== "toolCall") throw new Error("Unreachable tool-call frame state");
      block.arguments = parseStreamingJson(state.json);
    }
    return message;
  }
  return __toCommonJS(assistant_message_frame_exports);
})();
