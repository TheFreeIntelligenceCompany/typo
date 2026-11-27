// Pi 1.0.0 validation.ts and TypeBox 1.3.27 (MIT); see vendor/pi-ai/LICENSE and vendor/typebox/LICENSE.
var __defProp = Object.defineProperty;
var __export = (target, all) => {
  for (var name in all)
    __defProp(target, name, {
      get: all[name],
      enumerable: true,
      configurable: true,
      set: (newValue) => all[name] = () => newValue
    });
};

// typebox/build/system/arguments/arguments.mjs
var exports_arguments = {};
__export(exports_arguments, {
  Match: () => Match
});
function Match(args, match) {
  return match[args.length]?.(...args) ?? (() => {
    throw Error("Invalid Arguments");
  })();
}
// typebox/build/system/settings/settings.mjs
var exports_settings = {};
__export(exports_settings, {
  Set: () => Set2,
  Reset: () => Reset,
  Get: () => Get
});

// typebox/build/guard/emit.mjs
var exports_emit = {};
__export(exports_emit, {
  Ternary: () => Ternary,
  Statements: () => Statements,
  SomeAll: () => SomeAll2,
  Some: () => Some2,
  Return: () => Return,
  ReduceOr: () => ReduceOr,
  ReduceAnd: () => ReduceAnd,
  Or: () => Or,
  Not: () => Not,
  New: () => New,
  MultipleOf: () => MultipleOf,
  Member: () => Member,
  Keys: () => Keys2,
  IsUndefined: () => IsUndefined2,
  IsSymbol: () => IsSymbol2,
  IsString: () => IsString2,
  IsObjectNotArray: () => IsObjectNotArray2,
  IsObject: () => IsObject2,
  IsNumber: () => IsNumber2,
  IsNull: () => IsNull2,
  IsMinLength: () => IsMinLength3,
  IsMaxLength: () => IsMaxLength3,
  IsLessThan: () => IsLessThan2,
  IsLessEqualThan: () => IsLessEqualThan2,
  IsInteger: () => IsInteger2,
  IsGreaterThan: () => IsGreaterThan2,
  IsGreaterEqualThan: () => IsGreaterEqualThan2,
  IsFunction: () => IsFunction2,
  IsEqual: () => IsEqual2,
  IsDeepEqual: () => IsDeepEqual2,
  IsConstructor: () => IsConstructor2,
  IsBoolean: () => IsBoolean2,
  IsBigInt: () => IsBigInt2,
  IsArray: () => IsArray2,
  If: () => If,
  HasPropertyKey: () => HasPropertyKey2,
  Every: () => Every2,
  Entries: () => Entries2,
  Counted: () => Counted2,
  Constant: () => Constant,
  ConstDeclaration: () => ConstDeclaration,
  Call: () => Call,
  ArrowFunction: () => ArrowFunction,
  ArrayLiteral: () => ArrayLiteral,
  And: () => And
});

// typebox/build/guard/guard.mjs
var exports_guard = {};
__export(exports_guard, {
  Values: () => Values,
  Symbols: () => Symbols,
  SomeAll: () => SomeAll,
  Some: () => Some,
  ShiftLeft: () => ShiftLeft,
  Keys: () => Keys,
  IsValueLike: () => IsValueLike,
  IsUnsafePropertyKey: () => IsUnsafePropertyKey,
  IsUndefined: () => IsUndefined,
  IsSymbol: () => IsSymbol,
  IsString: () => IsString,
  IsObjectNotArray: () => IsObjectNotArray,
  IsObject: () => IsObject,
  IsNumber: () => IsNumber,
  IsNull: () => IsNull,
  IsMultipleOf: () => IsMultipleOf,
  IsMinLength: () => IsMinLength2,
  IsMaxLength: () => IsMaxLength2,
  IsLessThan: () => IsLessThan,
  IsLessEqualThan: () => IsLessEqualThan,
  IsInteger: () => IsInteger,
  IsGreaterThan: () => IsGreaterThan,
  IsGreaterEqualThan: () => IsGreaterEqualThan,
  IsFunction: () => IsFunction,
  IsEqual: () => IsEqual,
  IsDeepEqual: () => IsDeepEqual,
  IsConstructor: () => IsConstructor,
  IsClassInstance: () => IsClassInstance,
  IsBoolean: () => IsBoolean,
  IsBigInt: () => IsBigInt,
  IsArray: () => IsArray,
  HasPropertyKey: () => HasPropertyKey,
  GraphemeCount: () => GraphemeCount2,
  EveryAll: () => EveryAll,
  Every: () => Every,
  EntriesRegExp: () => EntriesRegExp,
  Entries: () => Entries,
  Counted: () => Counted
});

// typebox/build/guard/string.mjs
function IsBetween(value, min, max) {
  return value >= min && value <= max;
}
function IsZeroWidthJoiner(value) {
  return value === 8205;
}
function IsHighSurrogate(value) {
  return IsBetween(value, 55296, 56319);
}
function IsRegionalIndicator(value) {
  return IsBetween(value, 127462, 127487);
}
function IsVariationSelector(value) {
  return IsBetween(value, 65024, 65039);
}
function IsCombiningMark(value) {
  return IsBetween(value, 768, 879) || IsBetween(value, 6832, 6911) || IsBetween(value, 7616, 7679) || IsBetween(value, 65056, 65071);
}
function CodePointLength(value) {
  return value > 65535 ? 2 : 1;
}
function ConsumeModifiers(value, index) {
  while (index < value.length) {
    const point = value.codePointAt(index);
    if (IsCombiningMark(point) || IsVariationSelector(point)) {
      index += CodePointLength(point);
    } else {
      break;
    }
  }
  return index;
}
function NextGraphemeClusterIndex(value, clusterStart) {
  const startCP = value.codePointAt(clusterStart);
  let clusterEnd = clusterStart + CodePointLength(startCP);
  clusterEnd = ConsumeModifiers(value, clusterEnd);
  while (clusterEnd < value.length - 1 && IsZeroWidthJoiner(value.codePointAt(clusterEnd))) {
    const nextCP = value.codePointAt(clusterEnd + 1);
    clusterEnd += 1 + CodePointLength(nextCP);
    clusterEnd = ConsumeModifiers(value, clusterEnd);
  }
  if (IsRegionalIndicator(startCP) && clusterEnd < value.length && IsRegionalIndicator(value.codePointAt(clusterEnd))) {
    clusterEnd += CodePointLength(value.codePointAt(clusterEnd));
  }
  return clusterEnd;
}
function IsGraphemeCodePoint(value) {
  return value >= 768 && (IsHighSurrogate(value) || IsCombiningMark(value) || IsVariationSelector(value) || IsZeroWidthJoiner(value));
}
function GraphemeCount(value) {
  let count = 0;
  let index = 0;
  while (index < value.length) {
    index = NextGraphemeClusterIndex(value, index);
    count++;
  }
  return count;
}
function IsMinLengthSegmented(value, minLength) {
  let count = 0;
  let index = 0;
  while (index < value.length) {
    index = NextGraphemeClusterIndex(value, index);
    if (++count >= minLength)
      return true;
  }
  return false;
}
function IsMaxLengthSegmented(value, maxLength) {
  let count = 0;
  let index = 0;
  while (index < value.length) {
    index = NextGraphemeClusterIndex(value, index);
    if (++count > maxLength)
      return false;
  }
  return true;
}
function IsMinLength(value, minLength) {
  if (minLength === 0)
    return true;
  if (value.length < minLength)
    return false;
  let index = 0;
  while (true) {
    if (IsGraphemeCodePoint(value.charCodeAt(index))) {
      return IsMinLengthSegmented(value, minLength);
    }
    if (++index >= minLength)
      return true;
  }
}
function IsMaxLength(value, maxLength) {
  if (value.length <= maxLength)
    return true;
  let index = 0;
  while (true) {
    if (IsGraphemeCodePoint(value.charCodeAt(index))) {
      return IsMaxLengthSegmented(value, maxLength);
    }
    if (++index > maxLength)
      return false;
  }
}

// typebox/build/guard/guard.mjs
function IsArray(value) {
  return Array.isArray(value);
}
function IsBigInt(value) {
  return IsEqual(typeof value, "bigint");
}
function IsBoolean(value) {
  return IsEqual(typeof value, "boolean");
}
function IsConstructor(value) {
  if (IsUndefined(value) || !IsFunction(value))
    return false;
  const result = Function.prototype.toString.call(value);
  if (/^class\s/.test(result))
    return true;
  if (/\[native code\]/.test(result))
    return true;
  return false;
}
function IsFunction(value) {
  return IsEqual(typeof value, "function");
}
function IsInteger(value) {
  return Number.isInteger(value);
}
function IsNull(value) {
  return IsEqual(value, null);
}
function IsNumber(value) {
  return Number.isFinite(value);
}
function IsObjectNotArray(value) {
  return IsObject(value) && !IsArray(value);
}
function IsObject(value) {
  return IsEqual(typeof value, "object") && !IsNull(value);
}
function IsString(value) {
  return IsEqual(typeof value, "string");
}
function IsSymbol(value) {
  return IsEqual(typeof value, "symbol");
}
function IsUndefined(value) {
  return IsEqual(value, undefined);
}
function IsEqual(left, right) {
  return left === right;
}
function IsGreaterThan(left, right) {
  return left > right;
}
function IsLessThan(left, right) {
  return left < right;
}
function IsLessEqualThan(left, right) {
  return left <= right;
}
function IsGreaterEqualThan(left, right) {
  return left >= right;
}
function IsMultipleOf(dividend, divisor) {
  if (IsBigInt(dividend) || IsBigInt(divisor)) {
    return BigInt(dividend) % BigInt(divisor) === 0n;
  }
  const tolerance = 0.0000000001;
  if (!IsNumber(dividend))
    return true;
  if (IsInteger(dividend) && 1 / divisor % 1 === 0)
    return true;
  const mod = dividend % divisor;
  return Math.min(Math.abs(mod), Math.abs(mod - divisor), Math.abs(mod + divisor)) < tolerance;
}
function IsClassInstance(value) {
  if (!IsObject(value))
    return false;
  const proto = globalThis.Object.getPrototypeOf(value);
  if (IsNull(proto))
    return false;
  return IsEqual(typeof proto.constructor, "function") && !(IsEqual(proto.constructor, globalThis.Object) || IsEqual(proto.constructor.name, "Object"));
}
function IsValueLike(value) {
  return IsBigInt(value) || IsBoolean(value) || IsNull(value) || IsNumber(value) || IsString(value) || IsUndefined(value);
}
function GraphemeCount2(value) {
  return GraphemeCount(value);
}
function IsMaxLength2(value, length) {
  return IsMaxLength(value, length);
}
function IsMinLength2(value, length) {
  return IsMinLength(value, length);
}
function Every(value, offset, callback) {
  return value.every((item, index) => index < offset || callback(item, index));
}
function EveryAll(value, offset, callback) {
  let result = true;
  value.forEach((item, index) => {
    if (index >= offset && !callback(item, index))
      result = false;
  });
  return result;
}
function Some(value, callback) {
  return value.some((value2, index) => callback(value2, index));
}
function SomeAll(value, callback) {
  let result = false;
  value.forEach((item, index) => {
    if (callback(item, index))
      result = true;
  });
  return result;
}
function Counted(value, callback) {
  return value.reduce((result, value2, index) => callback(value2, index) ? ++result : result, 0);
}
function ShiftLeft(array, true_, false_) {
  return IsEqual(array.length, 0) ? false_() : true_(array[0], array.slice(1));
}
function IsUnsafePropertyKey(key) {
  return IsEqual(key, "__proto__") || IsEqual(key, "constructor") || IsEqual(key, "prototype");
}
function HasPropertyKey(value, key) {
  return IsUnsafePropertyKey(key) ? Object.prototype.hasOwnProperty.call(value, key) : (key in value);
}
function EntriesRegExp(value) {
  return Keys(value).map((key) => [new RegExp(`^${key}$`), value[key]]);
}
function Entries(value) {
  return Object.entries(value);
}
function Keys(value) {
  return Object.getOwnPropertyNames(value);
}
function Symbols(value) {
  return Object.getOwnPropertySymbols(value);
}
function Values(value) {
  return Object.values(value);
}
function DeepEqualObject(left, right) {
  if (!IsObject(right))
    return false;
  const keys = Keys(left);
  return IsEqual(keys.length, Keys(right).length) && keys.every((key) => IsDeepEqual(left[key], right[key]));
}
function DeepEqualArray(left, right) {
  return IsArray(right) && IsEqual(left.length, right.length) && left.every((_, index) => IsDeepEqual(left[index], right[index]));
}
function IsDeepEqual(left, right) {
  return IsArray(left) ? DeepEqualArray(left, right) : IsObject(left) ? DeepEqualObject(left, right) : IsEqual(left, right);
}

// typebox/build/guard/emit.mjs
var identifierRegExp = /^[\p{ID_Start}_$][\p{ID_Continue}_$\u200C\u200D]*$/u;
function IsIdentifier(value) {
  return identifierRegExp.test(value);
}
function And(left, right) {
  return `(${left} && ${right})`;
}
function Or(left, right) {
  return `(${left} || ${right})`;
}
function Not(expr) {
  return `!(${expr})`;
}
function IsArray2(value) {
  return `Array.isArray(${value})`;
}
function IsBigInt2(value) {
  return `typeof ${value} === "bigint"`;
}
function IsBoolean2(value) {
  return `typeof ${value} === "boolean"`;
}
function IsInteger2(value) {
  return `Number.isInteger(${value})`;
}
function IsNull2(value) {
  return `${value} === null`;
}
function IsNumber2(value) {
  return `Number.isFinite(${value})`;
}
function IsObjectNotArray2(value) {
  return And(IsObject2(value), Not(IsArray2(value)));
}
function IsObject2(value) {
  return `typeof ${value} === "object" && ${value} !== null`;
}
function IsString2(value) {
  return `typeof ${value} === "string"`;
}
function IsSymbol2(value) {
  return `typeof ${value} === "symbol"`;
}
function IsUndefined2(value) {
  return `${value} === undefined`;
}
function IsFunction2(value) {
  return `typeof ${value} === "function"`;
}
function IsConstructor2(value) {
  return `Guard.IsConstructor(${value})`;
}
function IsEqual2(left, right) {
  return `${left} === ${right}`;
}
function IsGreaterThan2(left, right) {
  return `${left} > ${right}`;
}
function IsLessThan2(left, right) {
  return `${left} < ${right}`;
}
function IsLessEqualThan2(left, right) {
  return `${left} <= ${right}`;
}
function IsGreaterEqualThan2(left, right) {
  return `${left} >= ${right}`;
}
function IsMinLength3(value, length) {
  return `Guard.IsMinLength(${value}, ${length})`;
}
function IsMaxLength3(value, length) {
  return `Guard.IsMaxLength(${value}, ${length})`;
}
function Every2(value, offset, params, expression) {
  return IsEqual(offset, "0") ? `${value}.every((${params[0]}, ${params[1]}) => (${expression}))` : `${value}.every((${params[0]}, ${params[1]}) => (${params[1]} < ${offset}) || (${expression}))`;
}
function Some2(value, params, expression) {
  return `${value}.some((${params[0]}, ${params[1]}) => ${expression})`;
}
function SomeAll2(value, params, expression) {
  return `((value) => { let result = false; value.forEach((${params[0]}, ${params[1]}) => { if (${expression}) result = true }); return result })(${value})`;
}
function Counted2(value, params, expression) {
  return `${value}.reduce((result, ${params[0]}, ${params[1]}) => (${expression}) ? ++result : result, 0)`;
}
function Entries2(value) {
  return `Object.entries(${value})`;
}
function Keys2(value) {
  return `Object.getOwnPropertyNames(${value})`;
}
function HasPropertyKey2(value, key) {
  const isProtoField = IsEqual(key, '"__proto__"') || IsEqual(key, '"constructor"');
  return isProtoField ? `Object.prototype.hasOwnProperty.call(${value}, ${key})` : `${key} in ${value}`;
}
function IsDeepEqual2(left, right) {
  return `Guard.IsDeepEqual(${left}, ${right})`;
}
function ArrayLiteral(elements) {
  return `[${elements.join(", ")}]`;
}
function ArrowFunction(parameters, body) {
  return `((${parameters.join(", ")}) => ${body})`;
}
function Call(value, arguments_) {
  return `${value}(${arguments_.join(", ")})`;
}
function New(value, arguments_) {
  return `new ${value}(${arguments_.join(", ")})`;
}
function Member(left, right) {
  return `${left}${IsIdentifier(right) ? `.${right}` : `[${Constant(right)}]`}`;
}
function Constant(value) {
  if (!IsValueLike(value))
    throw Error("Unsupported Constant");
  return IsString(value) ? JSON.stringify(value) : `${value}`;
}
function Ternary(condition, true_, false_) {
  return `(${condition} ? ${true_} : ${false_})`;
}
function Statements(statements) {
  return `{ ${statements.join("; ")}; }`;
}
function ConstDeclaration(identifier, expression) {
  return `const ${identifier} = ${expression}`;
}
function If(condition, then) {
  return `if(${condition}) { ${then} }`;
}
function Return(expression) {
  return `return ${expression}`;
}
function ReduceAnd(operands) {
  return IsEqual(operands.length, 0) ? "true" : operands.reduce((left, right) => And(left, right));
}
function ReduceOr(operands) {
  return IsEqual(operands.length, 0) ? "false" : operands.reduce((left, right) => Or(left, right));
}
function MultipleOf(dividend, divisor) {
  return `Guard.IsMultipleOf(${dividend}, ${divisor})`;
}
// typebox/build/guard/globals.mjs
var exports_globals = {};
__export(exports_globals, {
  IsUint8ClampedArray: () => IsUint8ClampedArray,
  IsUint8Array: () => IsUint8Array,
  IsUint32Array: () => IsUint32Array,
  IsUint16Array: () => IsUint16Array,
  IsTypeArray: () => IsTypeArray,
  IsString: () => IsString3,
  IsSet: () => IsSet,
  IsRegExp: () => IsRegExp,
  IsNumber: () => IsNumber3,
  IsMap: () => IsMap,
  IsInt8Array: () => IsInt8Array,
  IsInt32Array: () => IsInt32Array,
  IsInt16Array: () => IsInt16Array,
  IsFloat64Array: () => IsFloat64Array,
  IsFloat32Array: () => IsFloat32Array,
  IsDate: () => IsDate,
  IsBoolean: () => IsBoolean3,
  IsBigUint64Array: () => IsBigUint64Array,
  IsBigInt64Array: () => IsBigInt64Array
});
function IsBoolean3(value) {
  return value instanceof Boolean;
}
function IsNumber3(value) {
  return value instanceof Number;
}
function IsString3(value) {
  return value instanceof String;
}
function IsTypeArray(value) {
  return globalThis.ArrayBuffer.isView(value);
}
function IsInt8Array(value) {
  return value instanceof globalThis.Int8Array;
}
function IsUint8Array(value) {
  return value instanceof globalThis.Uint8Array;
}
function IsUint8ClampedArray(value) {
  return value instanceof globalThis.Uint8ClampedArray;
}
function IsInt16Array(value) {
  return value instanceof globalThis.Int16Array;
}
function IsUint16Array(value) {
  return value instanceof globalThis.Uint16Array;
}
function IsInt32Array(value) {
  return value instanceof globalThis.Int32Array;
}
function IsUint32Array(value) {
  return value instanceof globalThis.Uint32Array;
}
function IsFloat32Array(value) {
  return value instanceof globalThis.Float32Array;
}
function IsFloat64Array(value) {
  return value instanceof globalThis.Float64Array;
}
function IsBigInt64Array(value) {
  return value instanceof globalThis.BigInt64Array;
}
function IsBigUint64Array(value) {
  return value instanceof globalThis.BigUint64Array;
}
function IsRegExp(value) {
  return value instanceof globalThis.RegExp;
}
function IsDate(value) {
  return value instanceof globalThis.Date;
}
function IsSet(value) {
  return value instanceof globalThis.Set;
}
function IsMap(value) {
  return value instanceof globalThis.Map;
}
// typebox/build/guard/index.mjs
var guard_default = exports_guard;

// typebox/build/system/settings/settings.mjs
var settings = {
  immutableTypes: false,
  maxErrors: 8,
  maxInstantiationCount: 128,
  useAcceleration: true,
  exactOptionalPropertyTypes: false,
  enumerableKind: false,
  correctiveParse: false,
  unionPrioritySort: true
};
function Reset() {
  settings.immutableTypes = false;
  settings.maxErrors = 8;
  settings.maxInstantiationCount = 128;
  settings.useAcceleration = true;
  settings.exactOptionalPropertyTypes = false;
  settings.enumerableKind = false;
  settings.correctiveParse = false;
  settings.unionPrioritySort = true;
}
function Set2(options) {
  for (const key of exports_guard.Keys(options)) {
    const value = options[key];
    if (value !== undefined) {
      Object.defineProperty(settings, key, { value });
    }
  }
}
function Get() {
  return settings;
}
// typebox/build/schema/types/_refine.mjs
function IsRefine(value) {
  return exports_guard.HasPropertyKey(value, "~refine") && exports_guard.IsArray(value["~refine"]) && exports_guard.Every(value["~refine"], 0, (value2) => exports_guard.IsObject(value2) && exports_guard.HasPropertyKey(value2, "check") && exports_guard.HasPropertyKey(value2, "error") && exports_guard.IsFunction(value2.check) && exports_guard.IsFunction(value2.error));
}
// typebox/build/schema/types/schema.mjs
function IsSchemaObject(value) {
  return exports_guard.IsObject(value) && !exports_guard.IsArray(value);
}
function IsSchemaBoolean(value) {
  return exports_guard.IsBoolean(value);
}
function IsSchema(value) {
  return IsSchemaObject(value) || IsSchemaBoolean(value);
}

// typebox/build/schema/types/additionalItems.mjs
function IsAdditionalItems(schema) {
  return exports_guard.HasPropertyKey(schema, "additionalItems") && IsSchema(schema.additionalItems);
}
// typebox/build/schema/types/additionalProperties.mjs
function IsAdditionalProperties(schema) {
  return exports_guard.HasPropertyKey(schema, "additionalProperties") && IsSchema(schema.additionalProperties);
}
// typebox/build/schema/types/allOf.mjs
function IsAllOf(schema) {
  return exports_guard.HasPropertyKey(schema, "allOf") && exports_guard.IsArray(schema.allOf) && schema.allOf.every((value) => IsSchema(value));
}
// typebox/build/schema/types/anchor.mjs
function IsAnchor(schema) {
  return exports_guard.HasPropertyKey(schema, "$anchor") && exports_guard.IsString(schema.$anchor);
}
// typebox/build/schema/types/anyOf.mjs
function IsAnyOf(schema) {
  return exports_guard.HasPropertyKey(schema, "anyOf") && exports_guard.IsArray(schema.anyOf) && schema.anyOf.every((value) => IsSchema(value));
}
// typebox/build/schema/types/const.mjs
function IsConst(value) {
  return exports_guard.HasPropertyKey(value, "const");
}
// typebox/build/schema/types/contains.mjs
function IsContains(schema) {
  return exports_guard.HasPropertyKey(schema, "contains") && IsSchema(schema.contains);
}
// typebox/build/schema/types/default.mjs
function IsDefault(schema) {
  return exports_guard.HasPropertyKey(schema, "default");
}
// typebox/build/schema/types/dependencies.mjs
function IsDependencies(schema) {
  return exports_guard.HasPropertyKey(schema, "dependencies") && exports_guard.IsObject(schema.dependencies) && Object.values(schema.dependencies).every((value) => IsSchema(value) || exports_guard.IsArray(value) && value.every((value2) => exports_guard.IsString(value2)));
}
// typebox/build/schema/types/dependentRequired.mjs
function IsDependentRequired(schema) {
  return exports_guard.HasPropertyKey(schema, "dependentRequired") && exports_guard.IsObject(schema.dependentRequired) && Object.values(schema.dependentRequired).every((value) => exports_guard.IsArray(value) && value.every((value2) => exports_guard.IsString(value2)));
}
// typebox/build/schema/types/dependentSchemas.mjs
function IsDependentSchemas(schema) {
  return exports_guard.HasPropertyKey(schema, "dependentSchemas") && exports_guard.IsObject(schema.dependentSchemas) && Object.values(schema.dependentSchemas).every((value) => IsSchema(value));
}
// typebox/build/schema/types/dynamicAnchor.mjs
function IsDynamicAnchor(schema) {
  return exports_guard.HasPropertyKey(schema, "$dynamicAnchor") && exports_guard.IsString(schema.$dynamicAnchor);
}
// typebox/build/schema/types/dynamicRef.mjs
function IsDynamicRef(schema) {
  return exports_guard.HasPropertyKey(schema, "$dynamicRef") && exports_guard.IsString(schema.$dynamicRef);
}
// typebox/build/schema/types/else.mjs
function IsElse(schema) {
  return exports_guard.HasPropertyKey(schema, "else") && IsSchema(schema.else);
}
// typebox/build/schema/types/enum.mjs
function IsEnum(schema) {
  return exports_guard.HasPropertyKey(schema, "enum") && exports_guard.IsArray(schema.enum);
}
// typebox/build/schema/types/exclusiveMaximum.mjs
function IsExclusiveMaximum(schema) {
  return exports_guard.HasPropertyKey(schema, "exclusiveMaximum") && (exports_guard.IsNumber(schema.exclusiveMaximum) || exports_guard.IsBigInt(schema.exclusiveMaximum));
}
// typebox/build/schema/types/exclusiveMinimum.mjs
function IsExclusiveMinimum(schema) {
  return exports_guard.HasPropertyKey(schema, "exclusiveMinimum") && (exports_guard.IsNumber(schema.exclusiveMinimum) || exports_guard.IsBigInt(schema.exclusiveMinimum));
}
// typebox/build/schema/types/format.mjs
function IsFormat(schema) {
  return exports_guard.HasPropertyKey(schema, "format") && exports_guard.IsString(schema.format);
}
// typebox/build/schema/types/id.mjs
function IsId(schema) {
  return exports_guard.HasPropertyKey(schema, "$id") && exports_guard.IsString(schema.$id);
}
// typebox/build/schema/types/if.mjs
function IsIf(schema) {
  return exports_guard.HasPropertyKey(schema, "if") && IsSchema(schema.if);
}
// typebox/build/schema/types/items.mjs
function IsItems(schema) {
  return exports_guard.HasPropertyKey(schema, "items") && (IsSchema(schema.items) || exports_guard.IsArray(schema.items) && schema.items.every((value) => {
    return IsSchema(value);
  }));
}
function IsItemsSized(schema) {
  return IsItems(schema) && exports_guard.IsArray(schema.items);
}
// typebox/build/schema/types/maximum.mjs
function IsMaximum(schema) {
  return exports_guard.HasPropertyKey(schema, "maximum") && (exports_guard.IsNumber(schema.maximum) || exports_guard.IsBigInt(schema.maximum));
}
// typebox/build/schema/types/maxContains.mjs
function IsMaxContains(schema) {
  return exports_guard.HasPropertyKey(schema, "maxContains") && exports_guard.IsNumber(schema.maxContains);
}
// typebox/build/schema/types/maxItems.mjs
function IsMaxItems(schema) {
  return exports_guard.HasPropertyKey(schema, "maxItems") && exports_guard.IsNumber(schema.maxItems);
}
// typebox/build/schema/types/maxLength.mjs
function IsMaxLength4(schema) {
  return exports_guard.HasPropertyKey(schema, "maxLength") && exports_guard.IsNumber(schema.maxLength);
}
// typebox/build/schema/types/maxProperties.mjs
function IsMaxProperties(schema) {
  return exports_guard.HasPropertyKey(schema, "maxProperties") && exports_guard.IsNumber(schema.maxProperties);
}
// typebox/build/schema/types/minimum.mjs
function IsMinimum(schema) {
  return exports_guard.HasPropertyKey(schema, "minimum") && (exports_guard.IsNumber(schema.minimum) || exports_guard.IsBigInt(schema.minimum));
}
// typebox/build/schema/types/minContains.mjs
function IsMinContains(schema) {
  return exports_guard.HasPropertyKey(schema, "minContains") && exports_guard.IsNumber(schema.minContains);
}
// typebox/build/schema/types/minItems.mjs
function IsMinItems(schema) {
  return exports_guard.HasPropertyKey(schema, "minItems") && exports_guard.IsNumber(schema.minItems);
}
// typebox/build/schema/types/minLength.mjs
function IsMinLength4(schema) {
  return exports_guard.HasPropertyKey(schema, "minLength") && exports_guard.IsNumber(schema.minLength);
}
// typebox/build/schema/types/minProperties.mjs
function IsMinProperties(schema) {
  return exports_guard.HasPropertyKey(schema, "minProperties") && exports_guard.IsNumber(schema.minProperties);
}
// typebox/build/schema/types/multipleOf.mjs
function IsMultipleOf2(schema) {
  return exports_guard.HasPropertyKey(schema, "multipleOf") && (exports_guard.IsNumber(schema.multipleOf) || exports_guard.IsBigInt(schema.multipleOf));
}
// typebox/build/schema/types/not.mjs
function IsNot(schema) {
  return exports_guard.HasPropertyKey(schema, "not") && IsSchema(schema.not);
}
// typebox/build/schema/types/oneOf.mjs
function IsOneOf(schema) {
  return exports_guard.HasPropertyKey(schema, "oneOf") && exports_guard.IsArray(schema.oneOf) && schema.oneOf.every((value) => IsSchema(value));
}
// typebox/build/schema/types/pattern.mjs
function IsPattern(schema) {
  return exports_guard.HasPropertyKey(schema, "pattern") && (exports_guard.IsString(schema.pattern) || schema.pattern instanceof RegExp);
}
// typebox/build/schema/types/patternProperties.mjs
function IsPatternProperties(schema) {
  return exports_guard.HasPropertyKey(schema, "patternProperties") && exports_guard.IsObject(schema.patternProperties) && Object.values(schema.patternProperties).every((value) => IsSchema(value));
}
// typebox/build/schema/types/prefixItems.mjs
function IsPrefixItems(schema) {
  return exports_guard.HasPropertyKey(schema, "prefixItems") && exports_guard.IsArray(schema.prefixItems) && schema.prefixItems.every((schema2) => IsSchema(schema2));
}
// typebox/build/schema/types/properties.mjs
function IsProperties(schema) {
  return exports_guard.HasPropertyKey(schema, "properties") && exports_guard.IsObject(schema.properties) && Object.values(schema.properties).every((value) => IsSchema(value));
}
// typebox/build/schema/types/propertyNames.mjs
function IsPropertyNames(schema) {
  return exports_guard.HasPropertyKey(schema, "propertyNames") && (exports_guard.IsObject(schema.propertyNames) || IsSchema(schema.propertyNames));
}
// typebox/build/schema/types/recursiveAnchor.mjs
function IsRecursiveAnchor(schema) {
  return exports_guard.HasPropertyKey(schema, "$recursiveAnchor") && exports_guard.IsBoolean(schema.$recursiveAnchor);
}
function IsRecursiveAnchorTrue(schema) {
  return IsRecursiveAnchor(schema) && exports_guard.IsEqual(schema.$recursiveAnchor, true);
}
// typebox/build/schema/types/recursiveRef.mjs
function IsRecursiveRef(schema) {
  return exports_guard.HasPropertyKey(schema, "$recursiveRef") && exports_guard.IsString(schema.$recursiveRef);
}
// typebox/build/schema/types/ref.mjs
function IsRef(schema) {
  return exports_guard.HasPropertyKey(schema, "$ref") && exports_guard.IsString(schema.$ref);
}
// typebox/build/schema/types/required.mjs
function IsRequired(schema) {
  return exports_guard.HasPropertyKey(schema, "required") && exports_guard.IsArray(schema.required) && schema.required.every((value) => exports_guard.IsString(value));
}
// typebox/build/schema/types/then.mjs
function IsThen(schema) {
  return exports_guard.HasPropertyKey(schema, "then") && IsSchema(schema.then);
}
// typebox/build/schema/types/type.mjs
function IsType(schema) {
  return exports_guard.HasPropertyKey(schema, "type") && (exports_guard.IsString(schema.type) || exports_guard.IsArray(schema.type) && schema.type.every((value) => exports_guard.IsString(value)));
}
// typebox/build/schema/types/uniqueItems.mjs
function IsUniqueItems(schema) {
  return exports_guard.HasPropertyKey(schema, "uniqueItems") && exports_guard.IsBoolean(schema.uniqueItems);
}
// typebox/build/schema/types/unevaluatedItems.mjs
function IsUnevaluatedItems(schema) {
  return exports_guard.HasPropertyKey(schema, "unevaluatedItems") && IsSchema(schema.unevaluatedItems);
}
// typebox/build/schema/types/unevaluatedProperties.mjs
function IsUnevaluatedProperties(schema) {
  return exports_guard.HasPropertyKey(schema, "unevaluatedProperties") && IsSchema(schema.unevaluatedProperties);
}
// typebox/build/schema/engine/_context.mjs
function HasUnevaluatedFromObject(value) {
  return IsUnevaluatedItems(value) || IsUnevaluatedProperties(value) || exports_guard.Some(exports_guard.Keys(value), (key) => HasUnevaluatedFromUnknown(value[key]));
}
function HasUnevaluatedFromArray(value) {
  return exports_guard.Some(value, (value2) => HasUnevaluatedFromUnknown(value2));
}
function HasUnevaluatedFromUnknown(value) {
  return exports_guard.IsArray(value) ? HasUnevaluatedFromArray(value) : exports_guard.IsObject(value) ? HasUnevaluatedFromObject(value) : false;
}
function HasUnevaluated(context, schema2) {
  return HasUnevaluatedFromUnknown(schema2) || exports_guard.Some(exports_guard.Keys(context), (key) => HasUnevaluatedFromUnknown(context[key]));
}

class BuildContext {
  constructor(hasUnevaluated) {
    this.hasUnevaluated = hasUnevaluated;
  }
  UseUnevaluated() {
    return this.hasUnevaluated;
  }
  Push() {
    return exports_emit.Call(exports_emit.Member("context", "Push"), []);
  }
  Pop() {
    return exports_emit.Call(exports_emit.Member("context", "Pop"), []);
  }
  AddIndex(index) {
    return exports_emit.Call(exports_emit.Member("context", "AddIndex"), [index]);
  }
  AddKey(key) {
    return exports_emit.Call(exports_emit.Member("context", "AddKey"), [key]);
  }
  Merge(results) {
    return exports_emit.Call(exports_emit.Member("context", "Merge"), [results]);
  }
}

class CheckContext {
  constructor() {
    const indices = new Set;
    const keys = new Set;
    this.stack = [{ indices, keys }];
  }
  Push() {
    const indices = new Set;
    const keys = new Set;
    this.stack.push({ indices, keys });
    return true;
  }
  Pop() {
    this.stack.pop();
    return true;
  }
  AddIndex(index) {
    this.GetIndices().add(index);
    return true;
  }
  AddKey(key) {
    this.GetKeys().add(key);
    return true;
  }
  GetIndices() {
    const top = this.stack[this.stack.length - 1];
    return top.indices;
  }
  GetKeys() {
    const top = this.stack[this.stack.length - 1];
    return top.keys;
  }
  Merge(results) {
    for (const context of results) {
      context.GetIndices().forEach((value) => this.GetIndices().add(value));
      context.GetKeys().forEach((value) => this.GetKeys().add(value));
    }
    return true;
  }
}

class ErrorContext extends CheckContext {
  constructor() {
    super();
    this.errors = [];
  }
  AtCapacity() {
    return this.errors.length >= exports_settings.Get().maxErrors;
  }
  AddError(error) {
    if (!this.AtCapacity())
      this.errors.push(error);
    return false;
  }
  GetErrors() {
    return this.errors;
  }
}
// typebox/build/schema/engine/_externals.mjs
var state = {
  identifier: "External",
  variables: []
};
function CreateVariable(value) {
  const call = `External[${state.variables.length}]`;
  state.variables.push(value);
  return call;
}
function ResetExternal() {
  state.variables = [];
}
function GetExternal() {
  return { ...state };
}
// typebox/build/schema/engine/_refine.mjs
function BuildRefine(_stack, _context, schema2, value) {
  const refinements = CreateVariable(schema2["~refine"].map((refinement) => refinement));
  return exports_emit.Every(refinements, exports_emit.Constant(0), ["refinement", "_"], exports_emit.Call(exports_emit.Member("refinement", "check"), [value]));
}
function CheckRefine(_stack, _context, schema2, value) {
  return exports_guard.Every(schema2["~refine"], 0, (refinement, _) => refinement.check(value));
}
function ErrorRefine(_stack, context, schemaPath, instancePath, schema2, value) {
  return exports_guard.EveryAll(schema2["~refine"], 0, (refinement, index) => {
    return refinement.check(value) || context.AddError({
      keyword: "~refine",
      schemaPath,
      instancePath,
      params: { index, message: refinement.error(value) }
    });
  });
}

// typebox/build/schema/engine/_unique.mjs
var index = 0;
function Unique() {
  return `var_${index++}`;
}

// typebox/build/schema/engine/additionalItems.mjs
function IsValid(schema2) {
  return IsItems(schema2) && exports_guard.IsArray(schema2.items);
}
function BuildAdditionalItemsStandard(stack, context, schema2, value) {
  const [item, index2] = [Unique(), Unique()];
  const isSchema = BuildSchemaPushStack(stack, context, schema2.additionalItems, item);
  const isLength = exports_emit.IsLessThan(index2, exports_emit.Constant(schema2.items.length));
  const addIndex = context.AddIndex(index2);
  return exports_emit.Every(value, exports_emit.Constant(0), [item, index2], exports_emit.Or(isLength, exports_emit.And(isSchema, addIndex)));
}
function BuildAdditionalItemsFast(stack, context, schema2, value) {
  const [item, index2] = [Unique(), Unique()];
  const isSchema = BuildSchemaPushStack(stack, context, schema2.additionalItems, item);
  const isLength = exports_emit.IsLessThan(index2, exports_emit.Constant(schema2.items.length));
  return exports_emit.Every(value, exports_emit.Constant(0), [item, index2], exports_emit.Or(isLength, isSchema));
}
function BuildAdditionalItems(stack, context, schema2, value) {
  if (!IsValid(schema2))
    return exports_emit.Constant(true);
  return context.UseUnevaluated() ? BuildAdditionalItemsStandard(stack, context, schema2, value) : BuildAdditionalItemsFast(stack, context, schema2, value);
}
function CheckAdditionalItems(stack, context, schema2, value) {
  if (!IsValid(schema2))
    return true;
  const isAdditionalItems = exports_guard.Every(value, 0, (item, index2) => {
    return exports_guard.IsLessThan(index2, schema2.items.length) || CheckSchemaPushStack(stack, context, schema2.additionalItems, item) && context.AddIndex(index2);
  });
  return isAdditionalItems;
}
function ErrorAdditionalItems(stack, context, schemaPath, instancePath, schema2, value) {
  if (!IsValid(schema2))
    return true;
  const isAdditionalItems = exports_guard.Every(value, 0, (item, index2) => {
    const nextSchemaPath = `${schemaPath}/additionalItems`;
    const nextInstancePath = `${instancePath}/${index2}`;
    return exports_guard.IsLessThan(index2, schema2.items.length) || ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema2.additionalItems, item) && context.AddIndex(index2);
  });
  return isAdditionalItems;
}

// typebox/build/schema/engine/_regexp.mjs
function UnicodeRegExp(pattern2) {
  return new RegExp(pattern2, "u");
}

// typebox/build/schema/engine/additionalProperties.mjs
function IsAdditionalPropertiesIgnored(context, additionalProperties2) {
  return !context.UseUnevaluated() && (exports_guard.IsEqual(additionalProperties2, true) || exports_guard.IsObject(additionalProperties2) && exports_guard.IsEqual(exports_guard.Keys(additionalProperties2).length, 0));
}
function GetPropertyKeyAsPattern(key) {
  const escaped = key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return `^${escaped}$`;
}
function GetPropertiesPattern(schema2) {
  const patterns = [];
  if (IsPatternProperties(schema2))
    patterns.push(...exports_guard.Keys(schema2.patternProperties));
  if (IsProperties(schema2))
    patterns.push(...exports_guard.Keys(schema2.properties).map(GetPropertyKeyAsPattern));
  return exports_guard.IsEqual(patterns.length, 0) ? "(?!)" : `(${patterns.join("|")})`;
}
function CanAdditionalPropertiesFast(_context, schema2, _value) {
  return IsRequired(schema2) && IsProperties(schema2) && !IsPatternProperties(schema2) && exports_guard.IsEqual(schema2.additionalProperties, false) && exports_guard.IsEqual(exports_guard.Keys(schema2.properties).length, schema2.required.length);
}
function BuildAdditionalPropertiesFast(_context, schema2, value) {
  return exports_emit.IsEqual(exports_emit.Member(exports_emit.Call(exports_emit.Member("Object", "getOwnPropertyNames"), [value]), "length"), exports_emit.Constant(schema2.required.length));
}
function BuildAdditionalPropertiesStandard(stack, context, schema2, value) {
  const [key, _index] = [Unique(), Unique()];
  const regexp = CreateVariable(UnicodeRegExp(GetPropertiesPattern(schema2)));
  const isSchema = BuildSchemaPushStack(stack, context, schema2.additionalProperties, `${value}[${key}]`);
  const isKey = exports_emit.Call(exports_emit.Member(regexp, "test"), [key]);
  const addKey = context.AddKey(key);
  const guarded = context.UseUnevaluated() ? exports_emit.Or(isKey, exports_emit.And(isSchema, addKey)) : exports_emit.Or(isKey, isSchema);
  const result = exports_emit.Every(exports_emit.Keys(value), exports_emit.Constant(0), [key, _index], guarded);
  return result;
}
function BuildAdditionalProperties(stack, context, schema2, value) {
  if (IsAdditionalPropertiesIgnored(context, schema2.additionalProperties))
    return exports_emit.Constant(true);
  return CanAdditionalPropertiesFast(context, schema2, value) ? BuildAdditionalPropertiesFast(context, schema2, value) : BuildAdditionalPropertiesStandard(stack, context, schema2, value);
}
function CheckAdditionalProperties(stack, context, schema2, value) {
  const regexp = UnicodeRegExp(GetPropertiesPattern(schema2));
  const isAdditionalProperties = exports_guard.Every(exports_guard.Keys(value), 0, (key, _index) => {
    return regexp.test(key) || CheckSchemaPushStack(stack, context, schema2.additionalProperties, value[key]) && context.AddKey(key);
  });
  return isAdditionalProperties;
}
function ErrorAdditionalProperties(stack, context, schemaPath, instancePath, schema2, value) {
  const regexp = UnicodeRegExp(GetPropertiesPattern(schema2));
  const additionalProperties2 = [];
  const isAdditionalProperties = exports_guard.EveryAll(exports_guard.Keys(value), 0, (key, _index) => {
    const nextSchemaPath = `${schemaPath}/additionalProperties`;
    const nextInstancePath = `${instancePath}/${key}`;
    const isAdditionalProperty = regexp.test(key) || ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema2.additionalProperties, value[key]) && context.AddKey(key);
    if (!isAdditionalProperty)
      additionalProperties2.push(key);
    return isAdditionalProperty;
  });
  return isAdditionalProperties || context.AddError({
    keyword: "additionalProperties",
    schemaPath,
    instancePath,
    params: { additionalProperties: additionalProperties2 }
  });
}

// typebox/build/schema/engine/_reducer.mjs
function Reducer(stack, context, schemas, value, check) {
  const results = exports_emit.ConstDeclaration("results", "[]");
  const context_n = schemas.map((_schema, index2) => exports_emit.ConstDeclaration(`context_${index2}`, exports_emit.New("CheckContext", [])));
  const condition_n = schemas.map((schema2, index2) => exports_emit.ConstDeclaration(`condition_${index2}`, exports_emit.Call(exports_emit.ArrowFunction(["context"], BuildSchema(stack, context, schema2, value)), [`context_${index2}`])));
  const checks = schemas.map((_schema, index2) => exports_emit.If(`condition_${index2}`, exports_emit.Call(exports_emit.Member("results", "push"), [`context_${index2}`])));
  const returns = exports_emit.Return(exports_emit.And(check, context.Merge("results")));
  return exports_emit.Call(exports_emit.ArrowFunction([], exports_emit.Statements([results, ...context_n, ...condition_n, ...checks, returns])), []);
}

// typebox/build/schema/engine/allOf.mjs
function BuildAllOfStandard(stack, context, schema2, value) {
  return Reducer(stack, context, schema2.allOf, value, exports_emit.IsEqual(exports_emit.Member("results", "length"), exports_emit.Constant(schema2.allOf.length)));
}
function BuildAllOfFast(stack, context, schema2, value) {
  return exports_emit.ReduceAnd(schema2.allOf.map((schema3) => BuildSchema(stack, context, schema3, value)));
}
function BuildAllOf(stack, context, schema2, value) {
  return context.UseUnevaluated() ? BuildAllOfStandard(stack, context, schema2, value) : BuildAllOfFast(stack, context, schema2, value);
}
function CheckAllOf(stack, context, schema2, value) {
  const results = schema2.allOf.reduce((result, schema3) => {
    const nextContext = new CheckContext;
    return CheckSchema(stack, nextContext, schema3, value) ? [...result, nextContext] : result;
  }, []);
  return exports_guard.IsEqual(results.length, schema2.allOf.length) && context.Merge(results);
}
function ErrorAllOf(stack, context, schemaPath, instancePath, schema2, value) {
  const failedContexts = [];
  const results = schema2.allOf.reduce((result, schema3, index2) => {
    const nextSchemaPath = `${schemaPath}/allOf/${index2}`;
    const nextContext = new ErrorContext;
    const isSchema = ErrorSchema(stack, nextContext, nextSchemaPath, instancePath, schema3, value);
    if (!isSchema)
      failedContexts.push(nextContext);
    return isSchema ? [...result, nextContext] : result;
  }, []);
  const isAllOf = exports_guard.IsEqual(results.length, schema2.allOf.length) && context.Merge(results);
  if (!isAllOf)
    failedContexts.forEach((failed) => failed.GetErrors().forEach((error) => context.AddError(error)));
  return isAllOf;
}

// typebox/build/schema/engine/anyOf.mjs
function BuildAnyOfStandard(stack, context, schema2, value) {
  return Reducer(stack, context, schema2.anyOf, value, exports_emit.IsGreaterThan(exports_emit.Member("results", "length"), exports_emit.Constant(0)));
}
function BuildAnyOfFast(stack, context, schema2, value) {
  return exports_emit.ReduceOr(schema2.anyOf.map((schema3) => BuildSchema(stack, context, schema3, value)));
}
function BuildAnyOf(stack, context, schema2, value) {
  return context.UseUnevaluated() ? BuildAnyOfStandard(stack, context, schema2, value) : BuildAnyOfFast(stack, context, schema2, value);
}
function CheckAnyOf(stack, context, schema2, value) {
  const results = schema2.anyOf.reduce((result, schema3) => {
    const nextContext = new CheckContext;
    return CheckSchema(stack, nextContext, schema3, value) ? [...result, nextContext] : result;
  }, []);
  return exports_guard.IsGreaterThan(results.length, 0) && context.Merge(results);
}
function ErrorAnyOf(stack, context, schemaPath, instancePath, schema2, value) {
  const failedContexts = [];
  const results = schema2.anyOf.reduce((result, schema3, index2) => {
    const nextContext = new ErrorContext;
    const nextSchemaPath = `${schemaPath}/anyOf/${index2}`;
    const isSchema = ErrorSchema(stack, nextContext, nextSchemaPath, instancePath, schema3, value);
    if (!isSchema)
      failedContexts.push(nextContext);
    return isSchema ? [...result, nextContext] : result;
  }, []);
  const isAnyOf = exports_guard.IsGreaterThan(results.length, 0) && context.Merge(results);
  if (!isAnyOf)
    failedContexts.forEach((failed) => failed.GetErrors().forEach((error) => context.AddError(error)));
  return isAnyOf || context.AddError({
    keyword: "anyOf",
    schemaPath,
    instancePath,
    params: {}
  });
}

// typebox/build/schema/engine/boolean.mjs
function BuildSchemaBoolean(_stack, _context, schema2, _value) {
  return schema2 ? exports_emit.Constant(true) : exports_emit.Constant(false);
}
function CheckSchemaBoolean(_stack, _context, schema2, _value) {
  return schema2;
}
function ErrorSchemaBoolean(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckSchemaBoolean(stack, context, schema2, value) || context.AddError({
    keyword: "boolean",
    schemaPath,
    instancePath,
    params: {}
  });
}

// typebox/build/schema/engine/const.mjs
function BuildConst(_stack, _context, schema2, value) {
  return exports_guard.IsValueLike(schema2.const) ? exports_emit.IsEqual(value, exports_emit.Constant(schema2.const)) : exports_emit.IsDeepEqual(value, CreateVariable(schema2.const));
}
function CheckConst(_stack, _context, schema2, value) {
  return exports_guard.IsValueLike(schema2.const) ? exports_guard.IsEqual(value, schema2.const) : exports_guard.IsDeepEqual(value, schema2.const);
}
function ErrorConst(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckConst(stack, context, schema2, value) || context.AddError({
    keyword: "const",
    schemaPath,
    instancePath,
    params: { allowedValue: schema2.const }
  });
}

// typebox/build/schema/engine/contains.mjs
function IsValid2(schema2) {
  return !(IsMinContains(schema2) && exports_guard.IsEqual(schema2.minContains, 0));
}
function BuildContainsStandard(stack, context, schema2, value) {
  const [item, index2] = [Unique(), Unique()];
  const isLength = exports_emit.Not(exports_emit.IsEqual(exports_emit.Member(value, "length"), exports_emit.Constant(0)));
  const isSome = exports_emit.SomeAll(value, [item, index2], exports_emit.And(BuildSchema(stack, context, schema2.contains, item), context.AddIndex(index2)));
  return exports_emit.And(isLength, isSome);
}
function BuildContainsFast(stack, context, schema2, value) {
  const [item] = [Unique()];
  const isLength = exports_emit.Not(exports_emit.IsEqual(exports_emit.Member(value, "length"), exports_emit.Constant(0)));
  const isSome = exports_emit.Some(value, [item, "_"], BuildSchema(stack, context, schema2.contains, item));
  return exports_emit.And(isLength, isSome);
}
function BuildContains(stack, context, schema2, value) {
  if (!IsValid2(schema2))
    return exports_emit.Constant(true);
  return context.UseUnevaluated() ? BuildContainsStandard(stack, context, schema2, value) : BuildContainsFast(stack, context, schema2, value);
}
function CheckContains(stack, context, schema2, value) {
  if (!IsValid2(schema2))
    return true;
  return !exports_guard.IsEqual(value.length, 0) && exports_guard.SomeAll(value, (item, index2) => {
    return CheckSchema(stack, context, schema2.contains, item) && context.AddIndex(index2);
  });
}
function ErrorContains(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckContains(stack, context, schema2, value) || context.AddError({
    keyword: "contains",
    schemaPath,
    instancePath,
    params: { minContains: 1 }
  });
}

// typebox/build/schema/engine/dependencies.mjs
function BuildDependencies(stack, context, schema2, value) {
  const isLength = exports_emit.IsEqual(exports_emit.Member(exports_emit.Keys(value), "length"), exports_emit.Constant(0));
  const isEveryDependency = exports_emit.ReduceAnd(exports_guard.Entries(schema2.dependencies).map(([key, schema3]) => {
    const notKey = exports_emit.Not(exports_emit.HasPropertyKey(value, exports_emit.Constant(key)));
    const isSchema = BuildSchema(stack, context, schema3, value);
    const isEveryKey = (schema4) => exports_emit.ReduceAnd(schema4.map((key2) => exports_emit.HasPropertyKey(value, exports_emit.Constant(key2))));
    return exports_emit.Or(notKey, exports_guard.IsArray(schema3) ? isEveryKey(schema3) : isSchema);
  }));
  return exports_emit.Or(isLength, isEveryDependency);
}
function CheckDependencies(stack, context, schema2, value) {
  const isLength = exports_guard.IsEqual(exports_guard.Keys(value).length, 0);
  const isEvery = exports_guard.Every(exports_guard.Entries(schema2.dependencies), 0, ([key, schema3]) => {
    return !exports_guard.HasPropertyKey(value, key) || (exports_guard.IsArray(schema3) ? schema3.every((key2) => exports_guard.HasPropertyKey(value, key2)) : CheckSchema(stack, context, schema3, value));
  });
  return isLength || isEvery;
}
function ErrorDependencies(stack, context, schemaPath, instancePath, schema2, value) {
  const isLength = exports_guard.IsEqual(exports_guard.Keys(value).length, 0);
  const isEvery = exports_guard.EveryAll(exports_guard.Entries(schema2.dependencies), 0, ([key, schema3]) => {
    const nextSchemaPath = `${schemaPath}/dependencies/${key}`;
    return !exports_guard.HasPropertyKey(value, key) || (exports_guard.IsArray(schema3) ? schema3.every((dependency) => exports_guard.HasPropertyKey(value, dependency) || context.AddError({
      keyword: "dependencies",
      schemaPath,
      instancePath,
      params: { property: key, dependencies: schema3 }
    })) : ErrorSchema(stack, context, nextSchemaPath, instancePath, schema3, value));
  });
  return isLength || isEvery;
}

// typebox/build/schema/engine/dependentRequired.mjs
function BuildDependentRequired(_stack, _context, schema2, value) {
  const isLength = exports_emit.IsEqual(exports_emit.Member(exports_emit.Keys(value), "length"), exports_emit.Constant(0));
  const isEvery = exports_emit.ReduceAnd(exports_guard.Entries(schema2.dependentRequired).map(([key, keys]) => {
    const notKey = exports_emit.Not(exports_emit.HasPropertyKey(value, exports_emit.Constant(key)));
    const everyKey = exports_emit.ReduceAnd(keys.map((key2) => exports_emit.HasPropertyKey(value, exports_emit.Constant(key2))));
    return exports_emit.Or(notKey, everyKey);
  }));
  return exports_emit.Or(isLength, isEvery);
}
function CheckDependentRequired(_stack, _context, schema2, value) {
  const isLength = exports_guard.IsEqual(exports_guard.Keys(value).length, 0);
  const isEvery = exports_guard.Every(exports_guard.Entries(schema2.dependentRequired), 0, ([key, keys]) => {
    return !exports_guard.HasPropertyKey(value, key) || keys.every((key2) => exports_guard.HasPropertyKey(value, key2));
  });
  return isLength || isEvery;
}
function ErrorDependentRequired(_stack, context, schemaPath, instancePath, schema2, value) {
  const isLength = exports_guard.IsEqual(exports_guard.Keys(value).length, 0);
  const isEveryEntry = exports_guard.EveryAll(exports_guard.Entries(schema2.dependentRequired), 0, ([key, keys]) => {
    return !exports_guard.HasPropertyKey(value, key) || exports_guard.EveryAll(keys, 0, (dependency) => exports_guard.HasPropertyKey(value, dependency) || context.AddError({
      keyword: "dependentRequired",
      schemaPath,
      instancePath,
      params: { property: key, dependencies: keys }
    }));
  });
  return isLength || isEveryEntry;
}

// typebox/build/schema/engine/dependentSchemas.mjs
function BuildDependentSchemas(stack, context, schema2, value) {
  const isLength = exports_emit.IsEqual(exports_emit.Member(exports_emit.Keys(value), "length"), exports_emit.Constant(0));
  const isEvery = exports_emit.ReduceAnd(exports_guard.Entries(schema2.dependentSchemas).map(([key, schema3]) => {
    const notKey = exports_emit.Not(exports_emit.HasPropertyKey(value, exports_emit.Constant(key)));
    const isSchema = BuildSchema(stack, context, schema3, value);
    return exports_emit.Or(notKey, isSchema);
  }));
  return exports_emit.Or(isLength, isEvery);
}
function CheckDependentSchemas(stack, context, schema2, value) {
  const isLength = exports_guard.IsEqual(exports_guard.Keys(value).length, 0);
  const isEvery = exports_guard.Every(exports_guard.Entries(schema2.dependentSchemas), 0, ([key, schema3]) => {
    return !exports_guard.HasPropertyKey(value, key) || CheckSchema(stack, context, schema3, value);
  });
  return isLength || isEvery;
}
function ErrorDependentSchemas(stack, context, schemaPath, instancePath, schema2, value) {
  const isLength = exports_guard.IsEqual(exports_guard.Keys(value).length, 0);
  const isEvery = exports_guard.EveryAll(exports_guard.Entries(schema2.dependentSchemas), 0, ([key, schema3]) => {
    const nextSchemaPath = `${schemaPath}/dependentSchemas/${key}`;
    return !exports_guard.HasPropertyKey(value, key) || ErrorSchema(stack, context, nextSchemaPath, instancePath, schema3, value);
  });
  return isLength || isEvery;
}

// typebox/build/schema/engine/dynamicRef.mjs
function BuildDynamicRef(stack, context, schema2, value) {
  const target = stack.DynamicRef(schema2) ?? false;
  return CreateFunction(stack, context, target, value);
}
function CheckDynamicRef(stack, context, schema2, value) {
  const target = stack.DynamicRef(schema2) ?? false;
  return IsSchema(target) && CheckSchema(stack, context, target, value);
}
function ErrorDynamicRef(stack, context, _schemaPath, instancePath, schema2, value) {
  const target = stack.DynamicRef(schema2) ?? false;
  return IsSchema(target) && ErrorSchema(stack, context, "#", instancePath, target, value);
}

// typebox/build/schema/engine/enum.mjs
function BuildEnum(_stack, _context, schema2, value) {
  return exports_emit.ReduceOr(schema2.enum.map((option) => {
    if (exports_guard.IsValueLike(option))
      return exports_emit.IsEqual(value, exports_emit.Constant(option));
    const variable = CreateVariable(option);
    return exports_emit.IsDeepEqual(value, variable);
  }));
}
function CheckEnum(_stack, _context, schema2, value) {
  return exports_guard.Some(schema2.enum, (option) => exports_guard.IsValueLike(option) ? exports_guard.IsEqual(value, option) : exports_guard.IsDeepEqual(value, option));
}
function ErrorEnum(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckEnum(stack, context, schema2, value) || context.AddError({
    keyword: "enum",
    schemaPath,
    instancePath,
    params: { allowedValues: schema2.enum }
  });
}

// typebox/build/schema/engine/exclusiveMaximum.mjs
function BuildExclusiveMaximum(_stack, _context, schema2, value) {
  return exports_emit.IsLessThan(value, exports_emit.Constant(schema2.exclusiveMaximum));
}
function CheckExclusiveMaximum(_stack, _context, schema2, value) {
  return exports_guard.IsLessThan(value, schema2.exclusiveMaximum);
}
function ErrorExclusiveMaximum(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckExclusiveMaximum(stack, context, schema2, value) || context.AddError({
    keyword: "exclusiveMaximum",
    schemaPath,
    instancePath,
    params: { comparison: "<", limit: schema2.exclusiveMaximum }
  });
}

// typebox/build/schema/engine/exclusiveMinimum.mjs
function BuildExclusiveMinimum(_stack, _context, schema2, value) {
  return exports_emit.IsGreaterThan(value, exports_emit.Constant(schema2.exclusiveMinimum));
}
function CheckExclusiveMinimum(_stack, _context, schema2, value) {
  return exports_guard.IsGreaterThan(value, schema2.exclusiveMinimum);
}
function ErrorExclusiveMinimum(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckExclusiveMinimum(stack, context, schema2, value) || context.AddError({
    keyword: "exclusiveMinimum",
    schemaPath,
    instancePath,
    params: { comparison: ">", limit: schema2.exclusiveMinimum }
  });
}

// typebox/build/format/format.mjs
var exports_format = {};
__export(exports_format, {
  Test: () => Test,
  Set: () => Set3,
  Reset: () => Reset2,
  IsUuid: () => IsUuid,
  IsUrl: () => IsUrl,
  IsUriTemplate: () => IsUriTemplate,
  IsUriReference: () => IsUriReference,
  IsUri: () => IsUri,
  IsTime: () => IsTime,
  IsRelativeJsonPointer: () => IsRelativeJsonPointer,
  IsRegex: () => IsRegex,
  IsJsonPointerUriFragment: () => IsJsonPointerUriFragment,
  IsJsonPointer: () => IsJsonPointer,
  IsIriReference: () => IsIriReference,
  IsIri: () => IsIri,
  IsIdnHostname: () => IsIdnHostname2,
  IsIdnEmail: () => IsIdnEmail,
  IsIPv6: () => IsIPv6,
  IsIPv4: () => IsIPv4,
  IsHostname: () => IsHostname2,
  IsEmail: () => IsEmail,
  IsDuration: () => IsDuration,
  IsDateTime: () => IsDateTime,
  IsDate: () => IsDate2,
  Has: () => Has,
  Get: () => Get2,
  Entries: () => Entries3,
  Clear: () => Clear
});

// typebox/build/format/date.mjs
var DAYS = [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
var DATE = /^(\d\d\d\d)-(\d\d)-(\d\d)$/;
function IsLeapYear(year) {
  return year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
}
function IsDate2(value) {
  const matches = DATE.exec(value);
  if (!matches)
    return false;
  const year = +matches[1];
  const month = +matches[2];
  const day = +matches[3];
  return month >= 1 && month <= 12 && day >= 1 && day <= (month === 2 && IsLeapYear(year) ? 29 : DAYS[month]);
}

// typebox/build/format/time.mjs
var TIME = /^(\d\d):(\d\d):(\d\d)(?:\.\d+)?(?:([Zz])|([+-])(\d\d):(\d\d))?$/;
function IsTime(value, strictTimeZone = true) {
  const matches = TIME.exec(value);
  if (!matches)
    return false;
  if (strictTimeZone && !matches[4] && !matches[5])
    return false;
  const hr = +matches[1];
  const min = +matches[2];
  const sec = +matches[3];
  if (hr > 23 || min > 59 || sec > 60)
    return false;
  if (matches[5]) {
    const tzH2 = +matches[6];
    const tzM2 = +matches[7];
    if (tzH2 > 23 || tzM2 > 59)
      return false;
  }
  if (sec < 60)
    return true;
  const tzSign = matches[5] === "-" ? -1 : 1;
  const tzH = +(matches[6] || 0);
  const tzM = +(matches[7] || 0);
  const totalUtcMin = hr * 60 + min - tzSign * (tzH * 60 + tzM);
  return (totalUtcMin % 1440 + 1440) % 1440 === 1439;
}

// typebox/build/format/date_time.mjs
function IsDateTime(value) {
  const dateTime = value.split(/T/i);
  return dateTime.length === 2 && IsDate2(dateTime[0]) && IsTime(dateTime[1]);
}

// typebox/build/format/duration.mjs
var Duration = /^P((\d+Y(\d+M(\d+D)?)?|\d+M(\d+D)?|\d+D)(T(\d+H(\d+M(\d+S)?)?|\d+M(\d+S)?|\d+S))?|T(\d+H(\d+M(\d+S)?)?|\d+M(\d+S)?|\d+S)|\d+W)$/;
function IsDuration(value) {
  return Duration.test(value);
}

// typebox/build/format/email.mjs
var Email = /^(?:[a-z0-9!#$%&'*+/=?^_`{|}~-]+(?:\.[a-z0-9!#$%&'*+/=?^_`{|}~-]+)*|"(?:[^"\\]|\\[\x20-\x7e])*")@(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)*|\[(?:IPv6:[a-f0-9:]+|(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])(?:\.(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])){3})\])$/i;
function IsEmail(value) {
  return Email.test(value);
}

// typebox/build/format/idna/pattern/pattern.mjs
var RE_RULE_HYPHEN_PLACEMENT = /^(?!-).*(?<!-)$/;
var RE_RULE_NOT_RESERVED_ACE = /^(?!..--)/;
var RE_ASCII_LDH = /^[a-zA-Z0-9-]*$/;
var RE_NON_ASCII = /[^\p{ASCII}]/u;
var RE_ASCII_DIGIT = /[0-9]/;
var RE_ARABIC_INDIC_DIGIT = /[\u{0660}-\u{0669}]/u;
var RE_EXT_ARABIC_INDIC_DIGIT = /[\u{06f0}-\u{06f9}]/u;
var RE_COMMON_SEPARATOR = /[\u{002e}\u{002c}\u{003a}\u{002f}]/u;
var RE_EUROPEAN_SEPARATOR = /[\u{002d}\u{002b}]/u;
var RE_MARK_NONSPACING = /\p{Mn}/u;
var RE_MARK_SPACING_COMBINING = /\p{Mc}/u;
var RE_COMBINING_MARK = /[\p{Mn}\p{Mc}\p{Me}]/u;
var RE_LETTER = /\p{L}/u;
var RE_NUMBER_DECIMAL = /\p{Nd}/u;
var RE_SCRIPT_GREEK = /\p{Script=Greek}/u;
var RE_SCRIPT_HEBREW = /\p{Script=Hebrew}/u;
var RE_SCRIPT_JAPANESE = /[\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Han}]/u;
var RE_SCRIPT_ARABIC_LETTER = /[\p{Script=Arabic}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Mandaic}]/u;
var RE_VIRAMA = /[\u{094d}\u{09cd}\u{0a4d}\u{0acd}\u{0b4d}\u{0bcd}\u{0c4d}\u{0ccd}\u{0d3b}\u{0d3c}\u{0d4d}\u{0dca}\u{1b44}\u{1baa}\u{1bab}\u{a9c0}\u{11046}\u{1107f}\u{110b9}\u{11133}\u{11134}\u{111c0}\u{11235}\u{1134d}\u{11442}\u{114c2}\u{115bf}\u{1163f}\u{116b6}\u{11c3f}\u{11d44}\u{11d45}]/u;
var RE_RFC5892_DISALLOWED = /[\u{0640}\u{07fa}\u{302e}\u{302f}\u{3031}\u{3032}\u{3033}\u{3034}\u{3035}\u{303b}]/u;
var RE_CONTEXTO_EXCEPTIONS = /[\u{00b7}\u{0375}\u{05f3}\u{05f4}\u{200c}\u{200d}\u{30fb}]/u;
var RE_PVALID_EXCEPTIONS = /[\u{00df}\u{03c2}\u{06fd}\u{06fe}\u{0f0b}\u{3007}]/u;
var RE_EUROPEAN_NUMBER = new RegExp([
  RE_ASCII_DIGIT,
  RE_EXT_ARABIC_INDIC_DIGIT
].map((regexp) => regexp.source).join("|"), "u");
var RE_PERMITTED_CATEGORY = new RegExp([
  RE_LETTER,
  RE_EUROPEAN_SEPARATOR,
  RE_COMMON_SEPARATOR,
  RE_NUMBER_DECIMAL,
  RE_MARK_NONSPACING,
  RE_MARK_SPACING_COMBINING,
  RE_CONTEXTO_EXCEPTIONS,
  RE_PVALID_EXCEPTIONS
].map((regexp) => regexp.source).join("|"), "u");

// typebox/build/format/idna/label/ascii.mjs
function IsAsciiLabel(value) {
  return RE_RULE_HYPHEN_PLACEMENT.test(value) && RE_RULE_NOT_RESERVED_ACE.test(value) && RE_ASCII_LDH.test(value);
}

// typebox/build/format/idna/format/puny.mjs
var PUNYCODE_BASE = 36;
var PUNYCODE_TMIN = 1;
var PUNYCODE_TMAX = 26;
var PUNYCODE_SKEW = 38;
var PUNYCODE_DAMP = 700;
var PUNYCODE_INITIAL_BIAS = 72;
var PUNYCODE_INITIAL_N = 128;
function ThrowDontCare() {
  throw null;
}
function IsAcePrefixed(value) {
  return value.toLowerCase().startsWith("xn--");
}
function Adapt(delta, numPoints, firstTime) {
  delta = firstTime ? Math.floor(delta / PUNYCODE_DAMP) : delta >> 1;
  delta += Math.floor(delta / numPoints);
  let k = 0;
  while (delta > (PUNYCODE_BASE - PUNYCODE_TMIN) * PUNYCODE_TMAX >> 1) {
    delta = Math.floor(delta / (PUNYCODE_BASE - PUNYCODE_TMIN));
    k += PUNYCODE_BASE;
  }
  return k + Math.floor((PUNYCODE_BASE - PUNYCODE_TMIN + 1) * delta / (delta + PUNYCODE_SKEW));
}
function Decode(value) {
  const output = [];
  let n = PUNYCODE_INITIAL_N;
  let i = 0;
  let bias = PUNYCODE_INITIAL_BIAS;
  const delimIdx = value.lastIndexOf("-");
  if (delimIdx > 0) {
    for (let j = 0;j < delimIdx; j++) {
      const cp = value.charCodeAt(j);
      if (cp >= 128)
        ThrowDontCare();
      output.push(cp);
    }
  }
  let inIdx = delimIdx < 0 ? 0 : delimIdx + 1;
  while (inIdx < value.length) {
    const oldi = i;
    let w = 1;
    let k = PUNYCODE_BASE;
    while (true) {
      if (inIdx >= value.length)
        ThrowDontCare();
      const ch = value.charCodeAt(inIdx++);
      let digit;
      if (ch >= 97 && ch <= 122)
        digit = ch - 97;
      else if (ch >= 48 && ch <= 57)
        digit = ch - 48 + 26;
      else
        ThrowDontCare();
      i += digit * w;
      const t = k <= bias ? PUNYCODE_TMIN : k >= bias + PUNYCODE_TMAX ? PUNYCODE_TMAX : k - bias;
      if (digit < t)
        break;
      w *= PUNYCODE_BASE - t;
      k += PUNYCODE_BASE;
    }
    const outLen = output.length + 1;
    bias = Adapt(i - oldi, outLen, oldi === 0);
    n += Math.floor(i / outLen);
    i %= outLen;
    output.splice(i, 0, n);
    i++;
  }
  return String.fromCodePoint(...output);
}
function DigitToChar(digit) {
  return digit < 26 ? String.fromCharCode(digit + 97) : String.fromCharCode(digit - 26 + 48);
}
var RE_REPLACE_NON_ASCII = new RegExp(RE_NON_ASCII.source, "gu");
function Encode(input) {
  const basic = input.replace(RE_REPLACE_NON_ASCII, "");
  const basicLength = basic.length;
  const result = basicLength > 0 ? [basic, "-"] : [];
  const codePoints = Array.from(input, (char) => char.codePointAt(0));
  let n = PUNYCODE_INITIAL_N;
  let delta = 0;
  let bias = PUNYCODE_INITIAL_BIAS;
  let handledCPCount = basicLength;
  while (handledCPCount < codePoints.length) {
    let m = Infinity;
    for (const cp of codePoints) {
      if (cp >= n && cp < m)
        m = cp;
    }
    delta += (m - n) * (handledCPCount + 1);
    n = m;
    for (const cp of codePoints) {
      if (cp < n)
        delta++;
      if (cp === n) {
        let q = delta;
        for (let k = PUNYCODE_BASE;; k += PUNYCODE_BASE) {
          const t = k <= bias ? PUNYCODE_TMIN : k >= bias + PUNYCODE_TMAX ? PUNYCODE_TMAX : k - bias;
          if (q < t)
            break;
          const digit = t + (q - t) % (PUNYCODE_BASE - t);
          result.push(DigitToChar(digit));
          q = Math.floor((q - t) / (PUNYCODE_BASE - t));
        }
        result.push(DigitToChar(q));
        bias = Adapt(delta, handledCPCount + 1, handledCPCount === basicLength);
        delta = 0;
        handledCPCount++;
      }
    }
    delta++;
    n++;
  }
  return result.join("");
}

// typebox/build/format/idna/format/bidi.mjs
var RE_RTL_ALLOWED = /^(?:R|AL|AN|EN|ES|CS|ET|ON|BN|NSM)$/;
var RE_LTR_ALLOWED = /^(?:L|EN|ES|CS|ET|ON|BN|NSM)$/;
var RE_RTL_CLASSES = /^(?:R|AL|AN)$/;
function HasBidiChars(value) {
  if (IsAcePrefixed(value)) {
    try {
      return HasRightToLeftCharacters(Decode(value.slice(4).toLowerCase()));
    } catch {
      return false;
    }
  }
  return HasRightToLeftCharacters(value);
}
function GetBidiClass(codePoint) {
  const char = String.fromCodePoint(codePoint);
  return RE_EUROPEAN_NUMBER.test(char) ? "EN" : RE_ARABIC_INDIC_DIGIT.test(char) ? "AN" : RE_MARK_NONSPACING.test(char) ? "NSM" : RE_SCRIPT_HEBREW.test(char) ? "R" : RE_SCRIPT_ARABIC_LETTER.test(char) ? "AL" : RE_LETTER.test(char) ? "L" : "ON";
}
function HasRightToLeftCharacters(value) {
  for (const ch of value)
    if (RE_RTL_CLASSES.test(GetBidiClass(ch.codePointAt(0))))
      return true;
  return false;
}
function SatisfiesBidiRule(value) {
  let isRtl = false;
  let allowed = RE_LTR_ALLOWED;
  let sawEN = false;
  let sawAN = false;
  let isFirst = true;
  for (const ch of value) {
    const bidiClass = GetBidiClass(ch.codePointAt(0));
    if (isFirst) {
      if (bidiClass !== "L" && bidiClass !== "R" && bidiClass !== "AL")
        return false;
      isRtl = bidiClass === "R" || bidiClass === "AL";
      allowed = isRtl ? RE_RTL_ALLOWED : RE_LTR_ALLOWED;
      isFirst = false;
    }
    if (!allowed.test(bidiClass))
      return false;
    if (bidiClass === "EN")
      sawEN = true;
    else if (bidiClass === "AN")
      sawAN = true;
  }
  if (isRtl && sawEN && sawAN)
    return false;
  return true;
}

// typebox/build/format/idna/label/unicode.mjs
function ExceedsMaxALabelLength(value) {
  return RE_NON_ASCII.test(value) && Encode(value).length + 4 > 63;
}
function HasInvalidHyphens(chars) {
  if (chars[0] === "-" || chars[chars.length - 1] === "-")
    return true;
  return chars.slice(2).join("").startsWith("--");
}
function IsUnicodeLabel(value) {
  if (ExceedsMaxALabelLength(value))
    return false;
  if (HasRightToLeftCharacters(value) && !SatisfiesBidiRule(value))
    return false;
  const chars = [...value];
  const codePoints = chars.map((c) => c.codePointAt(0));
  const length = codePoints.length;
  if (HasInvalidHyphens(chars))
    return false;
  if (RE_COMBINING_MARK.test(chars[0]))
    return false;
  let hasJapanese = false;
  for (let i = 0;i < length; i++) {
    const codePoint = codePoints[i];
    const char = chars[i];
    if (RE_RFC5892_DISALLOWED.test(char))
      return false;
    if (!RE_PERMITTED_CATEGORY.test(char))
      return false;
    if (RE_SCRIPT_JAPANESE.test(char))
      hasJapanese = true;
    const prev = codePoints[i - 1], next = codePoints[i + 1];
    switch (codePoint) {
      case 183:
        if (prev !== 108 || next !== 108)
          return false;
        break;
      case 885:
        if (!next || !RE_SCRIPT_GREEK.test(chars[i + 1]))
          return false;
        break;
      case 1523:
      case 1524:
        if (!prev || !RE_SCRIPT_HEBREW.test(chars[i - 1]))
          return false;
        break;
      case 8204:
        if (!prev || prev < 128 && !RE_VIRAMA.test(chars[i - 1]))
          return false;
        break;
      case 8205:
        if (!prev || !RE_VIRAMA.test(chars[i - 1]))
          return false;
        break;
      case 12539:
        break;
    }
  }
  if (value.includes("・") && !hasJapanese)
    return false;
  return true;
}

// typebox/build/format/idna/label/puny.mjs
function IsPunyLabel(value) {
  if (!IsAcePrefixed(value))
    return false;
  try {
    const body = value.slice(4).toLowerCase();
    if (body.lastIndexOf("-") === 0)
      return false;
    const decoded = Decode(body);
    if (!RE_NON_ASCII.test(decoded))
      return false;
    return IsUnicodeLabel(decoded);
  } catch {
    return false;
  }
}

// typebox/build/format/idna/hostname.mjs
function IsValidLabelLength(value) {
  return value.length > 0 && value.length <= 63;
}
function IsLabel(value) {
  return IsValidLabelLength(value) && (IsPunyLabel(value) || IsAsciiLabel(value));
}
function IsHostname(value) {
  if (value.length === 0 || value.length > 253)
    return false;
  if (value.charCodeAt(value.length - 1) === 46)
    return false;
  return value.split(".").every((label) => IsLabel(label));
}
// typebox/build/format/idna/idn-hostname.mjs
function IsValidLabelLength2(value) {
  return value.length > 0 && value.length <= 63;
}
function IsLabel2(value) {
  return IsValidLabelLength2(value) && (IsPunyLabel(value) || IsUnicodeLabel(value));
}
function NormalizeHostname(value) {
  return value.replace(/[\uff01-\uff5e]/g, (char) => String.fromCharCode(char.charCodeAt(0) - 65248)).normalize("NFC").replace(/[\u00ad\u034f\u180b-\u180d\u200b\ufe00-\ufe0f\u{e0100}-\u{e01ef}]/gu, "").replace(/[\u002E\u3002\uFF0E\uFF61]/g, ".");
}
function IsIdnHostname(value) {
  if (value.length === 0 || value.includes(" "))
    return false;
  const normalized = NormalizeHostname(value);
  if (normalized.length > 253)
    return false;
  const labels = normalized.split(".");
  const hasBidiChars = labels.some((label) => HasBidiChars(label));
  return labels.every((label) => IsLabel2(label) && (!hasBidiChars || SatisfiesBidiRule(label)));
}
// typebox/build/format/hostname.mjs
function IsHostname2(value) {
  return IsHostname(value);
}

// typebox/build/format/idn_email.mjs
var IdnEmail = /^(?:[A-Za-z0-9!#$%&'*+\/=?^_`{|}~\u{0080}-\u{10FFFF}-]+(?:\.[A-Za-z0-9!#$%&'*+\/=?^_`{|}~\u{0080}-\u{10FFFF}-]+)*|"(?:[^"\\]|\\.)*")@[\p{L}\p{N}](?:[\p{L}\p{N}-]{0,62})(?<!-)(?:\.[\p{L}\p{N}](?:[\p{L}\p{N}-]{0,62})(?<!-))*$/iu;
function IsIdnEmail(value) {
  return IdnEmail.test(value.normalize("NFC"));
}

// typebox/build/format/idn_hostname.mjs
function IsIdnHostname2(value) {
  return IsIdnHostname(value);
}

// typebox/build/format/ipv4.mjs
var IPv4 = /^(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)$/;
function IsIPv4(value) {
  return IPv4.test(value);
}

// typebox/build/format/ipv6.mjs
var IPv6 = /^(?:(?:(?:[0-9a-f]{1,4}:){6}|::(?:[0-9a-f]{1,4}:){5}|(?:[0-9a-f]{1,4})?::(?:[0-9a-f]{1,4}:){4}|(?:(?:[0-9a-f]{1,4}:)?[0-9a-f]{1,4})?::(?:[0-9a-f]{1,4}:){3}|(?:(?:[0-9a-f]{1,4}:){0,2}[0-9a-f]{1,4})?::(?:[0-9a-f]{1,4}:){2}|(?:(?:[0-9a-f]{1,4}:){0,3}[0-9a-f]{1,4})?::[0-9a-f]{1,4}:|(?:(?:[0-9a-f]{1,4}:){0,4}[0-9a-f]{1,4})?::)(?:[0-9a-f]{1,4}:[0-9a-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[0-9a-f]{1,4}:){0,5}[0-9a-f]{1,4})?::[0-9a-f]{1,4}|(?:(?:[0-9a-f]{1,4}:){0,6}[0-9a-f]{1,4})?::)$/i;
function IsIPv6(value) {
  return IPv6.test(value);
}

// typebox/build/format/iri_reference.mjs
var InvalidIriChars = /[\x00-\x20\x7F\\]|%(?![0-9a-fA-F]{2})/;
var MalformedScheme = /^[a-zA-Z][a-zA-Z0-9+\-.]*\/\//;
function IsIriReference(value) {
  return !InvalidIriChars.test(value) && !MalformedScheme.test(value) && URL.canParse(value, "http://example.com");
}

// typebox/build/format/iri.mjs
var IpvFutureMatchMaxLength = 2048;
var IpvFutureMatch = /\[[vV][0-9a-fA-F]+\.[^\]]+\]/;
var InvalidIriChars2 = /[\x00-\x20<>\^`{|}\\]/;
var InvalidPercentEncoding = /%(?![0-9a-fA-F]{2})/;
function NarrowIpvFuture(value) {
  return value.length < IpvFutureMatchMaxLength ? value.replace(IpvFutureMatch, "[::1]") : value;
}
function IsIri(value) {
  if (InvalidIriChars2.test(value))
    return false;
  if (InvalidPercentEncoding.test(value))
    return false;
  return URL.canParse(NarrowIpvFuture(value));
}

// typebox/build/format/json_pointer_uri_fragment.mjs
var JsonPointerUriFragment = /^#(?:\/(?:[a-z0-9_\-.!$&'()*+,;:=@]|%[0-9a-f]{2}|~0|~1)*)*$/i;
function IsJsonPointerUriFragment(value) {
  return JsonPointerUriFragment.test(value);
}

// typebox/build/format/json_pointer.mjs
var JsonPointer = /^(?:\/(?:[^~/]|~0|~1)*)*$/;
function IsJsonPointer(value) {
  return JsonPointer.test(value);
}

// typebox/build/format/regex.mjs
function IsRegex(value) {
  try {
    new RegExp(value, "u");
    return true;
  } catch {
    return false;
  }
}

// typebox/build/format/relative_json_pointer.mjs
var RelativeJsonPointer = /^(?:0|[1-9][0-9]*)(?:#|(?:\/(?:[^~/]|~0|~1)*)*)$/;
function IsRelativeJsonPointer(value) {
  return RelativeJsonPointer.test(value);
}

// typebox/build/format/uri_reference.mjs
var UriReference = /^(?:[a-z][a-z0-9+\-.]*:(?:\/\/(?:(?:[-a-z0-9._~!$&'()*+,;=:]|%[0-9a-f]{2})*@)?(?:\[(?:(?:(?:[\da-f]{1,4}:){6}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|::(?:[\da-f]{1,4}:){5}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:[\da-f]{1,4})?::(?:[\da-f]{1,4}:){4}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,1}[\da-f]{1,4})?::(?:[\da-f]{1,4}:){3}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,2}[\da-f]{1,4})?::(?:[\da-f]{1,4}:){2}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,3}[\da-f]{1,4})?::[\da-f]{1,4}:(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,4}[\da-f]{1,4})?::(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,5}[\da-f]{1,4})?::[\da-f]{1,4}|(?:(?:[\da-f]{1,4}:){0,6}[\da-f]{1,4})?::)|v[0-9a-f]+\.[-a-z0-9._~!$&'()*+,;=:]+)\]|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)|(?:[-a-z0-9._~!$&'()*+,;=]|%[0-9a-f]{2})*)(?::\d*)?(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*|\/(?:(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})+(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*)?|(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})+(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*)?|(?:\/\/(?:(?:[-a-z0-9._~!$&'()*+,;=:]|%[0-9a-f]{2})*@)?(?:\[(?:(?:(?:[\da-f]{1,4}:){6}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|::(?:[\da-f]{1,4}:){5}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:[\da-f]{1,4})?::(?:[\da-f]{1,4}:){4}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,1}[\da-f]{1,4})?::(?:[\da-f]{1,4}:){3}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,2}[\da-f]{1,4})?::(?:[\da-f]{1,4}:){2}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,3}[\da-f]{1,4})?::[\da-f]{1,4}:(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,4}[\da-f]{1,4})?::(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,5}[\da-f]{1,4})?::[\da-f]{1,4}|(?:(?:[\da-f]{1,4}:){0,6}[\da-f]{1,4})?::)|v[0-9a-f]+\.[-a-z0-9._~!$&'()*+,;=:]+)\]|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)|(?:[-a-z0-9._~!$&'()*+,;=]|%[0-9a-f]{2})*)(?::\d*)?(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*|\/(?:(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})+(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*)?|(?:[-a-z0-9._~!$&'()*+,;=@]|%[0-9a-f]{2})+(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*)?)(?:\?(?:[-a-z0-9._~!$&'()*+,;=:@/?]|%[0-9a-f]{2})*)?(?:#(?:[-a-z0-9._~!$&'()*+,;=:@/?]|%[0-9a-f]{2})*)?$/i;
function IsUriReference(value) {
  return UriReference.test(value);
}

// typebox/build/format/uri_template.mjs
var UriTemplate = /^(?:(?:[^\x00-\x20"<>%\\^`{|}\x7f]|%[0-9a-f]{2})|\{[+#./;?&=,!@|]?(?:[a-z0-9_]|%[0-9a-f]{2})+(?:\.(?:[a-z0-9_]|%[0-9a-f]{2})+)*(?::[1-9]\d{0,3}|\*)?(?:,(?:[a-z0-9_]|%[0-9a-f]{2})+(?:\.(?:[a-z0-9_]|%[0-9a-f]{2})+)*(?::[1-9]\d{0,3}|\*)?)*\})*$/i;
function IsUriTemplate(value) {
  return UriTemplate.test(value);
}

// typebox/build/format/uri.mjs
var Uri = /^[a-z][a-z0-9+\-.]*:(?:\/\/(?:(?:[-a-z0-9._~!$&'()*+,;=:]|%[0-9a-f]{2})*@)?(?:\[(?:(?:(?:[\da-f]{1,4}:){6}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|::(?:[\da-f]{1,4}:){5}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:[\da-f]{1,4})?::(?:[\da-f]{1,4}:){4}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,1}[\da-f]{1,4})?::(?:[\da-f]{1,4}:){3}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,2}[\da-f]{1,4})?::(?:[\da-f]{1,4}:){2}(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,3}[\da-f]{1,4})?::[\da-f]{1,4}:(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,4}[\da-f]{1,4})?::(?:[\da-f]{1,4}:[\da-f]{1,4}|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d))|(?:(?:[\da-f]{1,4}:){0,5}[\da-f]{1,4})?::[\da-f]{1,4}|(?:(?:[\da-f]{1,4}:){0,6}[\da-f]{1,4})?::)|v[0-9a-f]+\.[-a-z0-9._~!$&'()*+,;=:]+)\]|(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)|(?:[-a-z0-9._~!$&'()*+,;=]|%[0-9a-f]{2})*)(?::\d*)?(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*|\/(?:(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})+(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*)?|(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})+(?:\/(?:[-a-z0-9._~!$&'()*+,;=:@]|%[0-9a-f]{2})*)*)?(?:\?(?:[-a-z0-9._~!$&'()*+,;=:@/?]|%[0-9a-f]{2})*)?(?:#(?:[-a-z0-9._~!$&'()*+,;=:@/?]|%[0-9a-f]{2})*)?$/i;
function IsUri(value) {
  return Uri.test(value);
}

// typebox/build/format/url.mjs
function IsUrl(value) {
  return URL.canParse(value);
}

// typebox/build/format/uuid.mjs
var Uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
function IsUuid(value) {
  return Uuid.test(value);
}

// typebox/build/format/_registry.mjs
var formats = new Map;
function Clear() {
  formats.clear();
}
function Entries3() {
  return [...formats.entries()];
}
function Set3(format2, check) {
  formats.set(format2, check);
}
function Has(format2) {
  return formats.has(format2);
}
function Get2(format2) {
  return formats.get(format2);
}
function Test(format2, value) {
  return formats.get(format2)?.(value) ?? true;
}
function Reset2() {
  Clear();
  formats.set("date-time", IsDateTime);
  formats.set("date", IsDate2);
  formats.set("duration", IsDuration);
  formats.set("email", IsEmail);
  formats.set("hostname", IsHostname2);
  formats.set("idn-email", IsIdnEmail);
  formats.set("idn-hostname", IsIdnHostname2);
  formats.set("ipv4", IsIPv4);
  formats.set("ipv6", IsIPv6);
  formats.set("iri-reference", IsIriReference);
  formats.set("iri", IsIri);
  formats.set("json-pointer-uri-fragment", IsJsonPointerUriFragment);
  formats.set("json-pointer", IsJsonPointer);
  formats.set("regex", IsRegex);
  formats.set("relative-json-pointer", IsRelativeJsonPointer);
  formats.set("time", IsTime);
  formats.set("uri-reference", IsUriReference);
  formats.set("uri-template", IsUriTemplate);
  formats.set("uri", IsUri);
  formats.set("url", IsUrl);
  formats.set("uuid", IsUuid);
}
Reset2();
// typebox/build/schema/engine/format.mjs
function BuildFormat(_stack, _context, schema2, value) {
  return exports_emit.Call(exports_emit.Member("Format", "Test"), [exports_emit.Constant(schema2.format), value]);
}
function CheckFormat(_stack, _context, schema2, value) {
  return exports_format.Test(schema2.format, value);
}
function ErrorFormat(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckFormat(stack, context, schema2, value) || context.AddError({
    keyword: "format",
    schemaPath,
    instancePath,
    params: { format: schema2.format }
  });
}

// typebox/build/schema/engine/if.mjs
function BuildIf(stack, context, schema2, value) {
  const thenSchema = IsThen(schema2) ? schema2.then : true;
  const elseSchema = IsElse(schema2) ? schema2.else : true;
  return exports_emit.Ternary(BuildSchema(stack, context, schema2.if, value), BuildSchema(stack, context, thenSchema, value), BuildSchema(stack, context, elseSchema, value));
}
function CheckIf(stack, context, schema2, value) {
  const thenSchema = IsThen(schema2) ? schema2.then : true;
  const elseSchema = IsElse(schema2) ? schema2.else : true;
  return CheckSchema(stack, context, schema2.if, value) ? CheckSchema(stack, context, thenSchema, value) : CheckSchema(stack, context, elseSchema, value);
}
function ErrorIf(stack, context, schemaPath, instancePath, schema2, value) {
  const thenSchema = IsThen(schema2) ? schema2.then : true;
  const elseSchema = IsElse(schema2) ? schema2.else : true;
  const trueContext = new ErrorContext;
  const isIf = ErrorSchema(stack, trueContext, `${schemaPath}/if`, instancePath, schema2.if, value) ? ErrorSchema(stack, trueContext, `${schemaPath}/then`, instancePath, thenSchema, value) || context.AddError({
    keyword: "if",
    schemaPath,
    instancePath,
    params: { failingKeyword: "then" }
  }) : ErrorSchema(stack, context, `${schemaPath}/else`, instancePath, elseSchema, value) || context.AddError({
    keyword: "if",
    schemaPath,
    instancePath,
    params: { failingKeyword: "else" }
  });
  if (isIf)
    context.Merge([trueContext]);
  return isIf;
}

// typebox/build/schema/engine/items.mjs
function BuildItemsSizedStandard(stack, context, schema2, value) {
  return exports_emit.ReduceAnd(schema2.items.map((schema3, index2) => {
    const isLength = exports_emit.IsLessEqualThan(exports_emit.Member(value, "length"), exports_emit.Constant(index2));
    const isSchema = BuildSchemaPushStack(stack, context, schema3, `${value}[${index2}]`);
    const addIndex = context.AddIndex(exports_emit.Constant(index2));
    return exports_emit.Or(isLength, exports_emit.And(isSchema, addIndex));
  }));
}
function BuildItemsSizedFast(stack, context, schema2, value) {
  return exports_emit.ReduceAnd(schema2.items.map((schema3, index2) => {
    const isLength = exports_emit.IsLessEqualThan(exports_emit.Member(value, "length"), exports_emit.Constant(index2));
    const isSchema = BuildSchemaPushStack(stack, context, schema3, `${value}[${index2}]`);
    return exports_emit.Or(isLength, isSchema);
  }));
}
function BuildItemsSized(stack, context, schema2, value) {
  return context.UseUnevaluated() ? BuildItemsSizedStandard(stack, context, schema2, value) : BuildItemsSizedFast(stack, context, schema2, value);
}
function CheckItemsSized(stack, context, schema2, value) {
  return exports_guard.Every(schema2.items, 0, (schema3, index2) => {
    return exports_guard.IsLessEqualThan(value.length, index2) || CheckSchemaPushStack(stack, context, schema3, value[index2]) && context.AddIndex(index2);
  });
}
function ErrorItemsSized(stack, context, schemaPath, instancePath, schema2, value) {
  return exports_guard.EveryAll(schema2.items, 0, (schema3, index2) => {
    const nextSchemaPath = `${schemaPath}/items/${index2}`;
    const nextInstancePath = `${instancePath}/${index2}`;
    return exports_guard.IsLessEqualThan(value.length, index2) || ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema3, value[index2]) && context.AddIndex(index2);
  });
}
function BuildItemsUnsizedStandard(stack, context, schema2, value) {
  const offset = IsPrefixItems(schema2) ? schema2.prefixItems.length : 0;
  const isSchema = BuildSchemaPushStack(stack, context, schema2.items, "element");
  const addIndex = context.AddIndex("index");
  return exports_emit.Every(value, exports_emit.Constant(offset), ["element", "index"], exports_emit.And(isSchema, addIndex));
}
function BuildItemsUnsizedFast(stack, context, schema2, value) {
  const offset = IsPrefixItems(schema2) ? schema2.prefixItems.length : 0;
  const isSchema = BuildSchemaPushStack(stack, context, schema2.items, "element");
  return exports_emit.Every(value, exports_emit.Constant(offset), ["element", "index"], isSchema);
}
function BuildItemsUnsized(stack, context, schema2, value) {
  return context.UseUnevaluated() ? BuildItemsUnsizedStandard(stack, context, schema2, value) : BuildItemsUnsizedFast(stack, context, schema2, value);
}
function CheckItemsUnsized(stack, context, schema2, value) {
  const offset = IsPrefixItems(schema2) ? schema2.prefixItems.length : 0;
  return exports_guard.Every(value, offset, (element, index2) => {
    return CheckSchemaPushStack(stack, context, schema2.items, element) && context.AddIndex(index2);
  });
}
function ErrorItemsUnsized(stack, context, schemaPath, instancePath, schema2, value) {
  const offset = IsPrefixItems(schema2) ? schema2.prefixItems.length : 0;
  return exports_guard.EveryAll(value, offset, (element, index2) => {
    const nextSchemaPath = `${schemaPath}/items`;
    const nextInstancePath = `${instancePath}/${index2}`;
    return ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema2.items, element) && context.AddIndex(index2);
  });
}
function BuildItems(stack, context, schema2, value) {
  return IsItemsSized(schema2) ? BuildItemsSized(stack, context, schema2, value) : BuildItemsUnsized(stack, context, schema2, value);
}
function CheckItems(stack, context, schema2, value) {
  return IsItemsSized(schema2) ? CheckItemsSized(stack, context, schema2, value) : CheckItemsUnsized(stack, context, schema2, value);
}
function ErrorItems(stack, context, schemaPath, instancePath, schema2, value) {
  return IsItemsSized(schema2) ? ErrorItemsSized(stack, context, schemaPath, instancePath, schema2, value) : ErrorItemsUnsized(stack, context, schemaPath, instancePath, schema2, value);
}

// typebox/build/schema/engine/maxContains.mjs
function IsValid3(schema2) {
  return IsContains(schema2);
}
function BuildMaxContains(stack, context, schema2, value) {
  if (!IsValid3(schema2))
    return exports_emit.Constant(true);
  const [item] = [Unique()];
  const count = exports_emit.Counted(value, [item, "_"], BuildSchema(stack, context, schema2.contains, item));
  return exports_emit.IsLessEqualThan(count, exports_emit.Constant(schema2.maxContains));
}
function CheckMaxContains(stack, context, schema2, value) {
  if (!IsValid3(schema2))
    return true;
  const count = exports_guard.Counted(value, (item) => CheckSchema(stack, context, schema2.contains, item));
  return exports_guard.IsLessEqualThan(count, schema2.maxContains);
}
function ErrorMaxContains(stack, context, schemaPath, instancePath, schema2, value) {
  const minContains2 = IsMinContains(schema2) ? schema2.minContains : 1;
  return CheckMaxContains(stack, context, schema2, value) || context.AddError({
    keyword: "contains",
    schemaPath,
    instancePath,
    params: { minContains: minContains2, maxContains: schema2.maxContains }
  });
}

// typebox/build/schema/engine/maximum.mjs
function BuildMaximum(_stack, _context, schema2, value) {
  return exports_emit.IsLessEqualThan(value, exports_emit.Constant(schema2.maximum));
}
function CheckMaximum(_stack, _context, schema2, value) {
  return exports_guard.IsLessEqualThan(value, schema2.maximum);
}
function ErrorMaximum(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMaximum(stack, context, schema2, value) || context.AddError({
    keyword: "maximum",
    schemaPath,
    instancePath,
    params: { comparison: "<=", limit: schema2.maximum }
  });
}

// typebox/build/schema/engine/maxItems.mjs
function BuildMaxItems(_stack, _context, schema2, value) {
  return exports_emit.IsLessEqualThan(exports_emit.Member(value, "length"), exports_emit.Constant(schema2.maxItems));
}
function CheckMaxItems(_stack, _context, schema2, value) {
  return exports_guard.IsLessEqualThan(value.length, schema2.maxItems);
}
function ErrorMaxItems(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMaxItems(stack, context, schema2, value) || context.AddError({
    keyword: "maxItems",
    schemaPath,
    instancePath,
    params: { limit: schema2.maxItems }
  });
}

// typebox/build/schema/engine/maxLength.mjs
function BuildMaxLength(_stack, _context, schema2, value) {
  return exports_emit.IsMaxLength(value, exports_emit.Constant(schema2.maxLength));
}
function CheckMaxLength(_stack, _context, schema2, value) {
  return exports_guard.IsMaxLength(value, schema2.maxLength);
}
function ErrorMaxLength(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMaxLength(stack, context, schema2, value) || context.AddError({
    keyword: "maxLength",
    schemaPath,
    instancePath,
    params: { limit: schema2.maxLength }
  });
}

// typebox/build/schema/engine/maxProperties.mjs
function BuildMaxProperties(_stack, _context, schema2, value) {
  return exports_emit.IsLessEqualThan(exports_emit.Member(exports_emit.Keys(value), "length"), exports_emit.Constant(schema2.maxProperties));
}
function CheckMaxProperties(_stack, _context, schema2, value) {
  return exports_guard.IsLessEqualThan(exports_guard.Keys(value).length, schema2.maxProperties);
}
function ErrorMaxProperties(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMaxProperties(stack, context, schema2, value) || context.AddError({
    keyword: "maxProperties",
    schemaPath,
    instancePath,
    params: { limit: schema2.maxProperties }
  });
}

// typebox/build/schema/engine/minContains.mjs
function IsValid4(schema2) {
  return IsContains(schema2);
}
function BuildMinContainsStandard(stack, context, schema2, value) {
  const [item, index2] = [Unique(), Unique()];
  const count = exports_emit.Counted(value, [item, index2], exports_emit.And(BuildSchema(stack, context, schema2.contains, item), context.AddIndex(index2)));
  return exports_emit.IsGreaterEqualThan(count, exports_emit.Constant(schema2.minContains));
}
function BuildMinContainsFast(stack, context, schema2, value) {
  const [item] = [Unique()];
  const count = exports_emit.Counted(value, [item, "_"], BuildSchema(stack, context, schema2.contains, item));
  return exports_emit.IsGreaterEqualThan(count, exports_emit.Constant(schema2.minContains));
}
function BuildMinContains(stack, context, schema2, value) {
  if (!IsValid4(schema2))
    return exports_emit.Constant(true);
  return context.UseUnevaluated() ? BuildMinContainsStandard(stack, context, schema2, value) : BuildMinContainsFast(stack, context, schema2, value);
}
function CheckMinContains(stack, context, schema2, value) {
  if (!IsValid4(schema2))
    return true;
  const count = exports_guard.Counted(value, (item, index2) => CheckSchema(stack, context, schema2.contains, item) && context.AddIndex(index2));
  return exports_guard.IsGreaterEqualThan(count, schema2.minContains);
}
function ErrorMinContains(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMinContains(stack, context, schema2, value) || context.AddError({
    keyword: "contains",
    schemaPath,
    instancePath,
    params: { minContains: schema2.minContains }
  });
}

// typebox/build/schema/engine/minimum.mjs
function BuildMinimum(_stack, _context, schema2, value) {
  return exports_emit.IsGreaterEqualThan(value, exports_emit.Constant(schema2.minimum));
}
function CheckMinimum(_stack, _context, schema2, value) {
  return exports_guard.IsGreaterEqualThan(value, schema2.minimum);
}
function ErrorMinimum(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMinimum(stack, context, schema2, value) || context.AddError({
    keyword: "minimum",
    schemaPath,
    instancePath,
    params: { comparison: ">=", limit: schema2.minimum }
  });
}

// typebox/build/schema/engine/minItems.mjs
function BuildMinItems(_stack, _context, schema2, value) {
  return exports_emit.IsGreaterEqualThan(exports_emit.Member(value, "length"), exports_emit.Constant(schema2.minItems));
}
function CheckMinItems(_stack, _context, schema2, value) {
  return exports_guard.IsGreaterEqualThan(value.length, schema2.minItems);
}
function ErrorMinItems(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMinItems(stack, context, schema2, value) || context.AddError({
    keyword: "minItems",
    schemaPath,
    instancePath,
    params: { limit: schema2.minItems }
  });
}

// typebox/build/schema/engine/minLength.mjs
function BuildMinLength(_stack, _context, schema2, value) {
  return exports_emit.IsMinLength(value, exports_emit.Constant(schema2.minLength));
}
function CheckMinLength(_stack, _context, schema2, value) {
  return exports_guard.IsMinLength(value, schema2.minLength);
}
function ErrorMinLength(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMinLength(stack, context, schema2, value) || context.AddError({
    keyword: "minLength",
    schemaPath,
    instancePath,
    params: { limit: schema2.minLength }
  });
}

// typebox/build/schema/engine/minProperties.mjs
function BuildMinProperties(_stack, _context, schema2, value) {
  return exports_emit.IsGreaterEqualThan(exports_emit.Member(exports_emit.Keys(value), "length"), exports_emit.Constant(schema2.minProperties));
}
function CheckMinProperties(_stack, _context, schema2, value) {
  return exports_guard.IsGreaterEqualThan(exports_guard.Keys(value).length, schema2.minProperties);
}
function ErrorMinProperties(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMinProperties(stack, context, schema2, value) || context.AddError({
    keyword: "minProperties",
    schemaPath,
    instancePath,
    params: { limit: schema2.minProperties }
  });
}

// typebox/build/schema/engine/multipleOf.mjs
function BuildMultipleOf(_stack, _context, schema2, value) {
  return exports_emit.MultipleOf(value, exports_emit.Constant(schema2.multipleOf));
}
function CheckMultipleOf(_stack, _context, schema2, value) {
  return exports_guard.IsMultipleOf(value, schema2.multipleOf);
}
function ErrorMultipleOf(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckMultipleOf(stack, context, schema2, value) || context.AddError({
    keyword: "multipleOf",
    schemaPath,
    instancePath,
    params: { multipleOf: schema2.multipleOf }
  });
}

// typebox/build/schema/engine/not.mjs
function BuildNotStandard(stack, context, schema2, value) {
  return Reducer(stack, context, [schema2.not], value, exports_emit.Not(exports_emit.IsEqual(exports_emit.Member("results", "length"), exports_emit.Constant(1))));
}
function BuildNotFast(stack, context, schema2, value) {
  return exports_emit.Not(BuildSchema(stack, context, schema2.not, value));
}
function BuildNot(stack, context, schema2, value) {
  return context.UseUnevaluated() ? BuildNotStandard(stack, context, schema2, value) : BuildNotFast(stack, context, schema2, value);
}
function CheckNot(stack, context, schema2, value) {
  const nextContext = new CheckContext;
  const isSchema = !CheckSchema(stack, nextContext, schema2.not, value);
  const isNot = isSchema && context.Merge([nextContext]);
  return isNot;
}
function ErrorNot(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckNot(stack, context, schema2, value) || context.AddError({
    keyword: "not",
    schemaPath,
    instancePath,
    params: {}
  });
}

// typebox/build/schema/engine/oneOf.mjs
function BuildOneOfStandard(stack, context, schema2, value) {
  return Reducer(stack, context, schema2.oneOf, value, exports_emit.IsEqual(exports_emit.Member("results", "length"), exports_emit.Constant(1)));
}
function BuildOneOfFast(stack, context, schema2, value) {
  const [result] = [Unique()];
  const results = exports_emit.ArrayLiteral(schema2.oneOf.map((schema3) => BuildSchema(stack, context, schema3, value)));
  const count = exports_emit.Counted(results, [result, "_"], exports_emit.IsEqual(result, exports_emit.Constant(true)));
  return exports_emit.IsEqual(count, exports_emit.Constant(1));
}
function BuildOneOf(stack, context, schema2, value) {
  return context.UseUnevaluated() ? BuildOneOfStandard(stack, context, schema2, value) : BuildOneOfFast(stack, context, schema2, value);
}
function CheckOneOf(stack, context, schema2, value) {
  const passedContexts = schema2.oneOf.reduce((result, schema3) => {
    const nextContext = new CheckContext;
    return CheckSchema(stack, nextContext, schema3, value) ? [...result, nextContext] : result;
  }, []);
  return exports_guard.IsEqual(passedContexts.length, 1) && context.Merge(passedContexts);
}
function ErrorOneOf(stack, context, schemaPath, instancePath, schema2, value) {
  const failedContexts = [];
  const passingSchemas = [];
  const passedContexts = schema2.oneOf.reduce((result, schema3, index2) => {
    const nextContext = new ErrorContext;
    const nextSchemaPath = `${schemaPath}/oneOf/${index2}`;
    const isSchema = ErrorSchema(stack, nextContext, nextSchemaPath, instancePath, schema3, value);
    if (isSchema)
      passingSchemas.push(index2);
    if (!isSchema)
      failedContexts.push(nextContext);
    return isSchema ? [...result, nextContext] : result;
  }, []);
  const isOneOf = exports_guard.IsEqual(passedContexts.length, 1) && context.Merge(passedContexts);
  if (!isOneOf && exports_guard.IsEqual(passingSchemas.length, 0))
    failedContexts.forEach((failed) => failed.GetErrors().forEach((error) => context.AddError(error)));
  return isOneOf || context.AddError({
    keyword: "oneOf",
    schemaPath,
    instancePath,
    params: { passingSchemas }
  });
}

// typebox/build/schema/engine/pattern.mjs
function BuildPattern(_stack, _context, schema2, value) {
  const regexp = CreateVariable(exports_guard.IsString(schema2.pattern) ? UnicodeRegExp(schema2.pattern) : schema2.pattern);
  return exports_emit.Call(exports_emit.Member(regexp, "test"), [value]);
}
function CheckPattern(_stack, _context, schema2, value) {
  const regexp = exports_guard.IsString(schema2.pattern) ? UnicodeRegExp(schema2.pattern) : schema2.pattern;
  return regexp.test(value);
}
function ErrorPattern(stack, context, schemaPath, instancePath, schema2, value) {
  return CheckPattern(stack, context, schema2, value) || context.AddError({
    keyword: "pattern",
    schemaPath,
    instancePath,
    params: { pattern: schema2.pattern }
  });
}

// typebox/build/schema/engine/patternProperties.mjs
function BuildPatternProperties(stack, context, schema2, value) {
  return exports_emit.ReduceAnd(exports_guard.Entries(schema2.patternProperties).map(([pattern2, schema3]) => {
    const [key, prop] = [Unique(), Unique()];
    const regexp = CreateVariable(UnicodeRegExp(pattern2));
    const notKey = exports_emit.Not(exports_emit.Call(exports_emit.Member(regexp, "test"), [key]));
    const isSchema = BuildSchemaPushStack(stack, context, schema3, prop);
    const addKey = context.AddKey(key);
    const guarded = context.UseUnevaluated() ? exports_emit.Or(notKey, exports_emit.And(isSchema, addKey)) : exports_emit.Or(notKey, isSchema);
    return exports_emit.Every(exports_emit.Entries(value), exports_emit.Constant(0), [`[${key}, ${prop}]`, "_"], guarded);
  }));
}
function CheckPatternProperties(stack, context, schema2, value) {
  return exports_guard.Every(exports_guard.Entries(schema2.patternProperties), 0, ([pattern2, schema3]) => {
    const regexp = UnicodeRegExp(pattern2);
    return exports_guard.Every(exports_guard.Entries(value), 0, ([key, prop]) => {
      return !regexp.test(key) || CheckSchemaPushStack(stack, context, schema3, prop) && context.AddKey(key);
    });
  });
}
function ErrorPatternProperties(stack, context, schemaPath, instancePath, schema2, value) {
  return exports_guard.EveryAll(exports_guard.Entries(schema2.patternProperties), 0, ([pattern2, schema3]) => {
    const nextSchemaPath = `${schemaPath}/patternProperties/${pattern2}`;
    const regexp = UnicodeRegExp(pattern2);
    return exports_guard.EveryAll(exports_guard.Entries(value), 0, ([key, value2]) => {
      const nextInstancePath = `${instancePath}/${key}`;
      const notKey = !regexp.test(key);
      return notKey || ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema3, value2) && context.AddKey(key);
    });
  });
}

// typebox/build/schema/engine/prefixItems.mjs
function BuildPrefixItems(stack, context, schema2, value) {
  return exports_emit.ReduceAnd(schema2.prefixItems.map((schema3, index2) => {
    const isLength = exports_emit.IsLessEqualThan(exports_emit.Member(value, "length"), exports_emit.Constant(index2));
    const isSchema = BuildSchemaPushStack(stack, context, schema3, `${value}[${index2}]`);
    const addIndex = context.AddIndex(exports_emit.Constant(index2));
    const guarded = context.UseUnevaluated() ? exports_emit.And(isSchema, addIndex) : isSchema;
    return exports_emit.Or(isLength, guarded);
  }));
}
function CheckPrefixItems(stack, context, schema2, value) {
  return exports_guard.IsEqual(value.length, 0) || exports_guard.Every(schema2.prefixItems, 0, (schema3, index2) => {
    return exports_guard.IsLessEqualThan(value.length, index2) || CheckSchemaPushStack(stack, context, schema3, value[index2]) && context.AddIndex(index2);
  });
}
function ErrorPrefixItems(stack, context, schemaPath, instancePath, schema2, value) {
  return exports_guard.IsEqual(value.length, 0) || exports_guard.EveryAll(schema2.prefixItems, 0, (schema3, index2) => {
    const nextSchemaPath = `${schemaPath}/prefixItems/${index2}`;
    const nextInstancePath = `${instancePath}/${index2}`;
    return exports_guard.IsLessEqualThan(value.length, index2) || ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema3, value[index2]) && context.AddIndex(index2);
  });
}

// typebox/build/schema/engine/_exact_optional.mjs
function IsExactOptional(required2, key) {
  return required2.includes(key) || exports_settings.Get().exactOptionalPropertyTypes;
}
function InexactOptionalBuild(value, key) {
  return exports_emit.IsUndefined(exports_emit.Member(value, key));
}
function InexactOptionalCheck(value, key) {
  return exports_guard.IsUndefined(value[key]);
}

// typebox/build/schema/engine/properties.mjs
function BuildProperties(stack, context, schema2, value) {
  const required2 = IsRequired(schema2) ? schema2.required : [];
  const everyKey = exports_guard.Entries(schema2.properties).map(([key, schema3]) => {
    const notKey = exports_emit.Not(exports_emit.HasPropertyKey(value, exports_emit.Constant(key)));
    const isSchema = BuildSchemaPushStack(stack, context, schema3, exports_emit.Member(value, key));
    const addKey = context.AddKey(exports_emit.Constant(key));
    const guarded = context.UseUnevaluated() ? exports_emit.And(isSchema, addKey) : isSchema;
    const isProperty = required2.includes(key) ? guarded : exports_emit.Or(notKey, guarded);
    return IsExactOptional(required2, key) ? isProperty : exports_emit.Or(InexactOptionalBuild(value, key), isProperty);
  });
  return exports_emit.ReduceAnd(everyKey);
}
function CheckProperties(stack, context, schema2, value) {
  const required2 = IsRequired(schema2) ? schema2.required : [];
  const isProperties = exports_guard.Every(exports_guard.Entries(schema2.properties), 0, ([key, schema3]) => {
    const isProperty = !exports_guard.HasPropertyKey(value, key) || CheckSchemaPushStack(stack, context, schema3, value[key]) && context.AddKey(key);
    return IsExactOptional(required2, key) ? isProperty : InexactOptionalCheck(value, key) || isProperty;
  });
  return isProperties;
}
function ErrorProperties(stack, context, schemaPath, instancePath, schema2, value) {
  const required2 = IsRequired(schema2) ? schema2.required : [];
  const isProperties = exports_guard.EveryAll(exports_guard.Entries(schema2.properties), 0, ([key, schema3]) => {
    const nextSchemaPath = `${schemaPath}/properties/${key}`;
    const nextInstancePath = `${instancePath}/${key}`;
    const isProperty = () => !exports_guard.HasPropertyKey(value, key) || ErrorSchemaPushStack(stack, context, nextSchemaPath, nextInstancePath, schema3, value[key]) && context.AddKey(key);
    return IsExactOptional(required2, key) ? isProperty() : InexactOptionalCheck(value, key) || isProperty();
  });
  return isProperties;
}

// typebox/build/schema/engine/propertyNames.mjs
function BuildPropertyNames(stack, context, schema2, value) {
  const [key, _index] = [Unique(), Unique()];
  return exports_emit.Every(exports_emit.Keys(value), exports_emit.Constant(0), [key, _index], BuildSchema(stack, context, schema2.propertyNames, key));
}
function CheckPropertyNames(stack, context, schema2, value) {
  return exports_guard.Every(exports_guard.Keys(value), 0, (key, _index) => CheckSchema(stack, context, schema2.propertyNames, key));
}
function ErrorPropertyNames(stack, context, schemaPath, instancePath, schema2, value) {
  const propertyNames2 = [];
  const isPropertyNames = exports_guard.EveryAll(exports_guard.Keys(value), 0, (key, _index) => {
    const nextInstancePath = `${instancePath}/${key}`;
    const nextSchemaPath = `${schemaPath}/propertyNames`;
    const isPropertyName = ErrorSchema(stack, context, nextSchemaPath, nextInstancePath, schema2.propertyNames, key);
    if (!isPropertyName)
      propertyNames2.push(key);
    return isPropertyName;
  });
  return isPropertyNames || context.AddError({
    keyword: "propertyNames",
    schemaPath,
    instancePath,
    params: { propertyNames: propertyNames2 }
  });
}

// typebox/build/schema/engine/recursiveRef.mjs
function BuildRecursiveRef(stack, context, schema2, value) {
  const target = stack.RecursiveRef(schema2) ?? false;
  return CreateFunction(stack, context, target, value);
}
function CheckRecursiveRef(stack, context, schema2, value) {
  const target = stack.RecursiveRef(schema2) ?? false;
  return IsSchema(target) && CheckSchema(stack, context, target, value);
}
function ErrorRecursiveRef(stack, context, _schemaPath, instancePath, schema2, value) {
  const target = stack.RecursiveRef(schema2) ?? false;
  return IsSchema(target) && ErrorSchema(stack, context, "#", instancePath, target, value);
}

// typebox/build/schema/engine/ref.mjs
function BuildRefStandard(stack, context, target, value) {
  const interior = exports_emit.ArrowFunction(["context", "value"], CreateFunction(stack, context, target, "value"));
  const exterior = exports_emit.ArrowFunction(["context", "value"], exports_emit.Statements([
    exports_emit.ConstDeclaration("nextContext", exports_emit.New("CheckContext", [])),
    exports_emit.ConstDeclaration("result", exports_emit.Call(interior, ["nextContext", "value"])),
    exports_emit.If("result", context.Merge("[nextContext]")),
    exports_emit.Return("result")
  ]));
  return exports_emit.Call(exterior, ["context", value]);
}
function BuildRefFast(stack, context, target, value) {
  return CreateFunction(stack, context, target, value);
}
function BuildRef(stack, context, schema2, value) {
  const target = stack.Ref(schema2) ?? false;
  return context.UseUnevaluated() ? BuildRefStandard(stack, context, target, value) : BuildRefFast(stack, context, target, value);
}
function CheckRef(stack, context, schema2, value) {
  const target = stack.Ref(schema2) ?? false;
  const nextContext = new CheckContext;
  const result = IsSchema(target) && CheckSchema(stack, nextContext, target, value);
  if (result)
    context.Merge([nextContext]);
  return result;
}
function ErrorRef(stack, context, _schemaPath, instancePath, schema2, value) {
  const target = stack.Ref(schema2) ?? false;
  const nextContext = new ErrorContext;
  const result = IsSchema(target) && ErrorSchema(stack, nextContext, "#", instancePath, target, value);
  if (result)
    context.Merge([nextContext]);
  if (!result)
    nextContext.GetErrors().forEach((error) => context.AddError(error));
  return result;
}

// typebox/build/schema/engine/required.mjs
function BuildRequired(_stack, _context, schema2, value) {
  return exports_emit.ReduceAnd(schema2.required.map((key) => exports_emit.HasPropertyKey(value, exports_emit.Constant(key))));
}
function CheckRequired(_stack, _context, schema2, value) {
  return exports_guard.Every(schema2.required, 0, (key) => exports_guard.HasPropertyKey(value, key));
}
function ErrorRequired(_stack, context, schemaPath, instancePath, schema2, value) {
  const requiredProperties = [];
  const isRequired = exports_guard.EveryAll(schema2.required, 0, (key) => {
    const hasKey = exports_guard.HasPropertyKey(value, key);
    if (!hasKey)
      requiredProperties.push(key);
    return hasKey;
  });
  return isRequired || context.AddError({
    keyword: "required",
    schemaPath,
    instancePath,
    params: { requiredProperties }
  });
}

// typebox/build/schema/engine/type.mjs
function BuildTypeName(_stack, _context, type2, value) {
  return exports_guard.IsEqual(type2, "object") ? exports_emit.IsObjectNotArray(value) : exports_guard.IsEqual(type2, "array") ? exports_emit.IsArray(value) : exports_guard.IsEqual(type2, "boolean") ? exports_emit.IsBoolean(value) : exports_guard.IsEqual(type2, "integer") ? exports_emit.IsInteger(value) : exports_guard.IsEqual(type2, "number") ? exports_emit.IsNumber(value) : exports_guard.IsEqual(type2, "null") ? exports_emit.IsNull(value) : exports_guard.IsEqual(type2, "string") ? exports_emit.IsString(value) : exports_guard.IsEqual(type2, "bigint") ? exports_emit.IsBigInt(value) : exports_guard.IsEqual(type2, "constructor") ? exports_emit.IsConstructor(value) : exports_guard.IsEqual(type2, "function") ? exports_emit.IsFunction(value) : exports_guard.IsEqual(type2, "symbol") ? exports_emit.IsSymbol(value) : exports_guard.IsEqual(type2, "undefined") ? exports_emit.IsUndefined(value) : exports_guard.IsEqual(type2, "void") ? exports_emit.IsUndefined(value) : exports_emit.Constant(true);
}
function CheckTypeName(_stack, _context, type2, _schema, value) {
  return exports_guard.IsEqual(type2, "object") ? exports_guard.IsObjectNotArray(value) : exports_guard.IsEqual(type2, "array") ? exports_guard.IsArray(value) : exports_guard.IsEqual(type2, "boolean") ? exports_guard.IsBoolean(value) : exports_guard.IsEqual(type2, "integer") ? exports_guard.IsInteger(value) : exports_guard.IsEqual(type2, "number") ? exports_guard.IsNumber(value) : exports_guard.IsEqual(type2, "null") ? exports_guard.IsNull(value) : exports_guard.IsEqual(type2, "string") ? exports_guard.IsString(value) : exports_guard.IsEqual(type2, "bigint") ? exports_guard.IsBigInt(value) : exports_guard.IsEqual(type2, "constructor") ? exports_guard.IsConstructor(value) : exports_guard.IsEqual(type2, "function") ? exports_guard.IsFunction(value) : exports_guard.IsEqual(type2, "symbol") ? exports_guard.IsSymbol(value) : exports_guard.IsEqual(type2, "undefined") ? exports_guard.IsUndefined(value) : exports_guard.IsEqual(type2, "void") ? exports_guard.IsUndefined(value) : true;
}
function BuildTypeNames(stack, context, typenames, value) {
  return exports_emit.ReduceOr(typenames.map((type2) => BuildTypeName(stack, context, type2, value)));
}
function CheckTypeNames(stack, context, types, schema2, value) {
  return exports_guard.Some(types, (type2) => CheckTypeName(stack, context, type2, schema2, value));
}
function BuildType(stack, context, schema2, value) {
  return exports_guard.IsArray(schema2.type) ? BuildTypeNames(stack, context, schema2.type, value) : BuildTypeName(stack, context, schema2.type, value);
}
function CheckType(stack, context, schema2, value) {
  return exports_guard.IsArray(schema2.type) ? CheckTypeNames(stack, context, schema2.type, schema2, value) : CheckTypeName(stack, context, schema2.type, schema2, value);
}
function ErrorType(stack, context, schemaPath, instancePath, schema2, value) {
  const isType = exports_guard.IsArray(schema2.type) ? CheckTypeNames(stack, context, schema2.type, schema2, value) : CheckTypeName(stack, context, schema2.type, schema2, value);
  return isType || context.AddError({
    keyword: "type",
    schemaPath,
    instancePath,
    params: { type: schema2.type }
  });
}

// typebox/build/schema/engine/unevaluatedItems.mjs
function BuildUnevaluatedItems(stack, context, schema2, value) {
  const [index2, item] = [Unique(), Unique()];
  const indices = exports_emit.Call(exports_emit.Member("context", "GetIndices"), []);
  const hasIndex = exports_emit.Call(exports_emit.Member("indices", "has"), [index2]);
  const isSchema = BuildSchema(stack, context, schema2.unevaluatedItems, item);
  const addIndex = exports_emit.Call(exports_emit.Member("context", "AddIndex"), [index2]);
  const isEvery = exports_emit.Every(value, exports_emit.Constant(0), [item, index2], exports_emit.And(exports_emit.Or(hasIndex, isSchema), addIndex));
  return exports_emit.Call(exports_emit.ArrowFunction(["context"], exports_emit.Statements([
    exports_emit.ConstDeclaration("indices", indices),
    exports_emit.Return(isEvery)
  ])), ["context"]);
}
function CheckUnevaluatedItems(stack, context, schema2, value) {
  const indices = context.GetIndices();
  return exports_guard.Every(value, 0, (item, index2) => {
    return (indices.has(index2) || CheckSchema(stack, context, schema2.unevaluatedItems, item)) && context.AddIndex(index2);
  });
}
function ErrorUnevaluatedItems(stack, context, schemaPath, instancePath, schema2, value) {
  const indices = context.GetIndices();
  const unevaluatedItems2 = [];
  const isUnevaluatedItems = exports_guard.EveryAll(value, 0, (item, index2) => {
    const nextContext = new ErrorContext;
    const isEvaluatedItem = (indices.has(index2) || ErrorSchema(stack, nextContext, schemaPath, instancePath, schema2.unevaluatedItems, item)) && context.AddIndex(index2);
    if (!isEvaluatedItem)
      unevaluatedItems2.push(index2);
    return isEvaluatedItem;
  });
  return isUnevaluatedItems || context.AddError({
    keyword: "unevaluatedItems",
    schemaPath,
    instancePath,
    params: { unevaluatedItems: unevaluatedItems2 }
  });
}

// typebox/build/schema/engine/unevaluatedProperties.mjs
function BuildUnevaluatedProperties(stack, context, schema2, value) {
  const [key, prop] = [Unique(), Unique()];
  const keys = exports_emit.Call(exports_emit.Member("context", "GetKeys"), []);
  const hasKey = exports_emit.Call(exports_emit.Member("keys", "has"), [key]);
  const addKey = exports_emit.Call(exports_emit.Member("context", "AddKey"), [key]);
  const isSchema = BuildSchema(stack, context, schema2.unevaluatedProperties, prop);
  const isEvery = exports_emit.Every(exports_emit.Entries(value), exports_emit.Constant(0), [`[${key}, ${prop}]`, "_"], exports_emit.Or(hasKey, exports_emit.And(isSchema, addKey)));
  return exports_emit.Call(exports_emit.ArrowFunction(["context"], exports_emit.Statements([
    exports_emit.ConstDeclaration("keys", keys),
    exports_emit.Return(isEvery)
  ])), ["context"]);
}
function CheckUnevaluatedProperties(stack, context, schema2, value) {
  const keys = context.GetKeys();
  return exports_guard.Every(exports_guard.Entries(value), 0, ([key, prop]) => {
    return keys.has(key) || CheckSchema(stack, context, schema2.unevaluatedProperties, prop) && context.AddKey(key);
  });
}
function ErrorUnevaluatedProperties(stack, context, schemaPath, instancePath, schema2, value) {
  const keys = context.GetKeys();
  const unevaluatedProperties2 = [];
  const isUnevaluatedProperties = exports_guard.EveryAll(exports_guard.Entries(value), 0, ([key, prop]) => {
    const nextContext = new ErrorContext;
    const isEvaluatedProperty = keys.has(key) || ErrorSchema(stack, nextContext, schemaPath, instancePath, schema2.unevaluatedProperties, prop) && context.AddKey(key);
    if (!isEvaluatedProperty)
      unevaluatedProperties2.push(key);
    return isEvaluatedProperty;
  });
  return isUnevaluatedProperties || context.AddError({
    keyword: "unevaluatedProperties",
    schemaPath,
    instancePath,
    params: { unevaluatedProperties: unevaluatedProperties2 }
  });
}

// typebox/build/system/hashing/hash.mjs
var exports_hash = {};
__export(exports_hash, {
  HashCode: () => HashCode,
  Hash: () => Hash
});

// typebox/build/system/unreachable/unreachable.mjs
function Unreachable() {
  throw new Error("Unreachable");
}
// typebox/build/system/hashing/hash.mjs
function InstanceKeys(value) {
  const propertyKeys = new Set;
  let current = value;
  while (current && current !== Object.prototype) {
    for (const key of Reflect.ownKeys(current)) {
      if (key !== "constructor" && typeof key !== "symbol")
        propertyKeys.add(key);
    }
    current = Object.getPrototypeOf(current);
  }
  return [...propertyKeys];
}
function IsIEEE754(value) {
  return typeof value === "number";
}
var ByteMarker;
(function(ByteMarker2) {
  ByteMarker2[ByteMarker2["Array"] = 0] = "Array";
  ByteMarker2[ByteMarker2["BigInt"] = 1] = "BigInt";
  ByteMarker2[ByteMarker2["Boolean"] = 2] = "Boolean";
  ByteMarker2[ByteMarker2["Date"] = 3] = "Date";
  ByteMarker2[ByteMarker2["Constructor"] = 4] = "Constructor";
  ByteMarker2[ByteMarker2["Function"] = 5] = "Function";
  ByteMarker2[ByteMarker2["Null"] = 6] = "Null";
  ByteMarker2[ByteMarker2["Number"] = 7] = "Number";
  ByteMarker2[ByteMarker2["Object"] = 8] = "Object";
  ByteMarker2[ByteMarker2["RegExp"] = 9] = "RegExp";
  ByteMarker2[ByteMarker2["String"] = 10] = "String";
  ByteMarker2[ByteMarker2["Symbol"] = 11] = "Symbol";
  ByteMarker2[ByteMarker2["TypeArray"] = 12] = "TypeArray";
  ByteMarker2[ByteMarker2["Undefined"] = 13] = "Undefined";
})(ByteMarker || (ByteMarker = {}));
var Accumulator = BigInt("14695981039346656037");
var [Prime, Size] = [BigInt("1099511628211"), BigInt("18446744073709551616")];
var Bytes = Array.from({ length: 256 }).map((_, i) => BigInt(i));
var F64 = new Float64Array(1);
var F64In = new DataView(F64.buffer);
var F64Out = new Uint8Array(F64.buffer);
function FNV1A64_OP(byte) {
  Accumulator = Accumulator ^ Bytes[byte];
  Accumulator = Accumulator * Prime % Size;
}
function FromArray(value) {
  FNV1A64_OP(ByteMarker.Array);
  for (const item of value) {
    FromValue(item);
  }
}
function FromBigInt(value) {
  FNV1A64_OP(ByteMarker.BigInt);
  F64In.setBigInt64(0, value);
  for (const byte of F64Out) {
    FNV1A64_OP(byte);
  }
}
function FromBoolean(value) {
  FNV1A64_OP(ByteMarker.Boolean);
  FNV1A64_OP(value ? 1 : 0);
}
function FromConstructor(value) {
  FNV1A64_OP(ByteMarker.Constructor);
  FromValue(value.toString());
}
function FromDate(value) {
  FNV1A64_OP(ByteMarker.Date);
  FromValue(value.getTime());
}
function FromFunction(value) {
  FNV1A64_OP(ByteMarker.Function);
  FromValue(value.toString());
}
function FromNull(_value) {
  FNV1A64_OP(ByteMarker.Null);
}
function FromNumber(value) {
  FNV1A64_OP(ByteMarker.Number);
  F64In.setFloat64(0, value, true);
  for (const byte of F64Out) {
    FNV1A64_OP(byte);
  }
}
function FromObject(value) {
  FNV1A64_OP(ByteMarker.Object);
  for (const key of InstanceKeys(value).sort()) {
    FromValue(key);
    FromValue(value[key]);
  }
}
function FromRegExp(value) {
  FNV1A64_OP(ByteMarker.RegExp);
  FromString(value.toString());
}
var encoder = new TextEncoder;
function FromString(value) {
  FNV1A64_OP(ByteMarker.String);
  for (const byte of encoder.encode(value)) {
    FNV1A64_OP(byte);
  }
}
function FromSymbol(value) {
  FNV1A64_OP(ByteMarker.Symbol);
  FromValue(value.toString());
}
function FromTypeArray(value) {
  FNV1A64_OP(ByteMarker.TypeArray);
  const buffer = new Uint8Array(value.buffer);
  for (let i = 0;i < buffer.length; i++) {
    FNV1A64_OP(buffer[i]);
  }
}
function FromUndefined(_value) {
  return FNV1A64_OP(ByteMarker.Undefined);
}
function FromValue(value) {
  return exports_globals.IsTypeArray(value) ? FromTypeArray(value) : exports_globals.IsDate(value) ? FromDate(value) : exports_globals.IsRegExp(value) ? FromRegExp(value) : exports_globals.IsBoolean(value) ? FromBoolean(value.valueOf()) : exports_globals.IsString(value) ? FromString(value.valueOf()) : exports_globals.IsNumber(value) ? FromNumber(value.valueOf()) : IsIEEE754(value) ? FromNumber(value) : exports_guard.IsArray(value) ? FromArray(value) : exports_guard.IsBoolean(value) ? FromBoolean(value) : exports_guard.IsBigInt(value) ? FromBigInt(value) : exports_guard.IsConstructor(value) ? FromConstructor(value) : exports_guard.IsNull(value) ? FromNull(value) : exports_guard.IsObject(value) ? FromObject(value) : exports_guard.IsString(value) ? FromString(value) : exports_guard.IsSymbol(value) ? FromSymbol(value) : exports_guard.IsUndefined(value) ? FromUndefined(value) : exports_guard.IsFunction(value) ? FromFunction(value) : Unreachable();
}
function HashCode(value) {
  Accumulator = BigInt("14695981039346656037");
  FromValue(value);
  return Accumulator;
}
function Hash(value) {
  return HashCode(value).toString(16).padStart(16, "0");
}
// typebox/build/schema/engine/uniqueItems.mjs
function IsValid5(schema2) {
  return !exports_guard.IsEqual(schema2.uniqueItems, false);
}
function BuildUniqueItems(_stack, _context, schema2, value) {
  if (!IsValid5(schema2))
    return exports_emit.Constant(true);
  const set = exports_emit.Member(exports_emit.New("Set", [exports_emit.Call(exports_emit.Member(value, "map"), [exports_emit.Member("Hashing", "Hash")])]), "size");
  const isLength = exports_emit.Member(value, "length");
  return exports_emit.IsEqual(set, isLength);
}
function CheckUniqueItems(_stack, _context, schema2, value) {
  if (!IsValid5(schema2))
    return true;
  const set = new Set(value.map(exports_hash.Hash)).size;
  const isLength = value.length;
  return exports_guard.IsEqual(set, isLength);
}
function ErrorUniqueItems(_stack, context, schemaPath, instancePath, schema2, value) {
  if (!IsValid5(schema2))
    return true;
  const set = new Set;
  const duplicateItems = value.reduce((result, value2, index2) => {
    const hash = exports_hash.Hash(value2);
    if (set.has(hash))
      return [...result, index2];
    set.add(hash);
    return result;
  }, []);
  const isUniqueItems = exports_guard.IsEqual(duplicateItems.length, 0);
  return isUniqueItems || context.AddError({
    keyword: "uniqueItems",
    schemaPath,
    instancePath,
    params: { duplicateItems }
  });
}

// typebox/build/schema/engine/schema.mjs
function HasTypeName(schema2, typename) {
  return IsType(schema2) && (exports_guard.IsArray(schema2.type) && exports_guard.IsGreaterThan(schema2.type.length, 0) && exports_guard.Every(schema2.type, 0, (type2) => exports_guard.IsEqual(type2, typename)) || exports_guard.IsEqual(schema2.type, typename));
}
function HasObjectType(schema2) {
  return HasTypeName(schema2, "object");
}
function HasObjectKeywords(schema2) {
  return IsSchemaObject(schema2) && (IsAdditionalProperties(schema2) || IsDependencies(schema2) || IsDependentRequired(schema2) || IsDependentSchemas(schema2) || IsProperties(schema2) || IsPatternProperties(schema2) || IsPropertyNames(schema2) || IsMinProperties(schema2) || IsMaxProperties(schema2) || IsRequired(schema2) || IsUnevaluatedProperties(schema2));
}
function HasArrayType(schema2) {
  return HasTypeName(schema2, "array");
}
function HasArrayKeywords(schema2) {
  return IsSchemaObject(schema2) && (IsAdditionalItems(schema2) || IsItems(schema2) || IsContains(schema2) || IsMaxContains(schema2) || IsMaxItems(schema2) || IsMinContains(schema2) || IsMinItems(schema2) || IsPrefixItems(schema2) || IsUnevaluatedItems(schema2) || IsUniqueItems(schema2));
}
function HasStringType(schema2) {
  return HasTypeName(schema2, "string");
}
function HasStringKeywords(schema2) {
  return IsSchemaObject(schema2) && (IsMinLength4(schema2) || IsMaxLength4(schema2) || IsFormat(schema2) || IsPattern(schema2));
}
function HasNumberType(schema2) {
  return HasTypeName(schema2, "number") || HasTypeName(schema2, "bigint");
}
function HasNumberKeywords(schema2) {
  return IsSchemaObject(schema2) && (IsMinimum(schema2) || IsMaximum(schema2) || IsExclusiveMaximum(schema2) || IsExclusiveMinimum(schema2) || IsMultipleOf2(schema2));
}
function BuildSchemaPushStack(stack, context, schema2, value) {
  return context.UseUnevaluated() ? exports_emit.And(exports_emit.And(context.Push(), BuildSchema(stack, context, schema2, value)), context.Pop()) : BuildSchema(stack, context, schema2, value);
}
function BuildSchema(stack, context, schema2, value) {
  stack.Push(schema2);
  const conditions = [];
  if (IsSchemaBoolean(schema2))
    return BuildSchemaBoolean(stack, context, schema2, value);
  if (IsType(schema2))
    conditions.push(BuildType(stack, context, schema2, value));
  if (HasObjectKeywords(schema2)) {
    const constraints = [];
    if (IsRequired(schema2))
      constraints.push(BuildRequired(stack, context, schema2, value));
    if (IsAdditionalProperties(schema2))
      constraints.push(BuildAdditionalProperties(stack, context, schema2, value));
    if (IsDependencies(schema2))
      constraints.push(BuildDependencies(stack, context, schema2, value));
    if (IsDependentRequired(schema2))
      constraints.push(BuildDependentRequired(stack, context, schema2, value));
    if (IsDependentSchemas(schema2))
      constraints.push(BuildDependentSchemas(stack, context, schema2, value));
    if (IsPatternProperties(schema2))
      constraints.push(BuildPatternProperties(stack, context, schema2, value));
    if (IsProperties(schema2))
      constraints.push(BuildProperties(stack, context, schema2, value));
    if (IsPropertyNames(schema2))
      constraints.push(BuildPropertyNames(stack, context, schema2, value));
    if (IsMinProperties(schema2))
      constraints.push(BuildMinProperties(stack, context, schema2, value));
    if (IsMaxProperties(schema2))
      constraints.push(BuildMaxProperties(stack, context, schema2, value));
    const reduced = exports_emit.ReduceAnd(constraints);
    const guarded = exports_emit.Or(exports_emit.Not(exports_emit.IsObjectNotArray(value)), reduced);
    conditions.push(HasObjectType(schema2) ? reduced : guarded);
  }
  if (HasArrayKeywords(schema2)) {
    const constraints = [];
    if (IsAdditionalItems(schema2))
      constraints.push(BuildAdditionalItems(stack, context, schema2, value));
    if (IsContains(schema2))
      constraints.push(BuildContains(stack, context, schema2, value));
    if (IsItems(schema2))
      constraints.push(BuildItems(stack, context, schema2, value));
    if (IsMaxContains(schema2))
      constraints.push(BuildMaxContains(stack, context, schema2, value));
    if (IsMaxItems(schema2))
      constraints.push(BuildMaxItems(stack, context, schema2, value));
    if (IsMinContains(schema2))
      constraints.push(BuildMinContains(stack, context, schema2, value));
    if (IsMinItems(schema2))
      constraints.push(BuildMinItems(stack, context, schema2, value));
    if (IsPrefixItems(schema2))
      constraints.push(BuildPrefixItems(stack, context, schema2, value));
    if (IsUniqueItems(schema2))
      constraints.push(BuildUniqueItems(stack, context, schema2, value));
    const reduced = exports_emit.ReduceAnd(constraints);
    const guarded = exports_emit.Or(exports_emit.Not(exports_emit.IsArray(value)), reduced);
    conditions.push(HasArrayType(schema2) ? reduced : guarded);
  }
  if (HasStringKeywords(schema2)) {
    const constraints = [];
    if (IsMaxLength4(schema2))
      constraints.push(BuildMaxLength(stack, context, schema2, value));
    if (IsMinLength4(schema2))
      constraints.push(BuildMinLength(stack, context, schema2, value));
    if (IsFormat(schema2))
      constraints.push(BuildFormat(stack, context, schema2, value));
    if (IsPattern(schema2))
      constraints.push(BuildPattern(stack, context, schema2, value));
    const reduced = exports_emit.ReduceAnd(constraints);
    const guarded = exports_emit.Or(exports_emit.Not(exports_emit.IsString(value)), reduced);
    conditions.push(HasStringType(schema2) ? reduced : guarded);
  }
  if (HasNumberKeywords(schema2)) {
    const constraints = [];
    if (IsExclusiveMaximum(schema2))
      constraints.push(BuildExclusiveMaximum(stack, context, schema2, value));
    if (IsExclusiveMinimum(schema2))
      constraints.push(BuildExclusiveMinimum(stack, context, schema2, value));
    if (IsMaximum(schema2))
      constraints.push(BuildMaximum(stack, context, schema2, value));
    if (IsMinimum(schema2))
      constraints.push(BuildMinimum(stack, context, schema2, value));
    if (IsMultipleOf2(schema2))
      constraints.push(BuildMultipleOf(stack, context, schema2, value));
    const reduced = exports_emit.ReduceAnd(constraints);
    const guarded = exports_emit.Or(exports_emit.Not(exports_emit.Or(exports_emit.IsNumber(value), exports_emit.IsBigInt(value))), reduced);
    conditions.push(HasNumberType(schema2) ? reduced : guarded);
  }
  if (IsRef(schema2))
    conditions.push(BuildRef(stack, context, schema2, value));
  if (IsRecursiveRef(schema2))
    conditions.push(BuildRecursiveRef(stack, context, schema2, value));
  if (IsDynamicRef(schema2))
    conditions.push(BuildDynamicRef(stack, context, schema2, value));
  if (IsConst(schema2))
    conditions.push(BuildConst(stack, context, schema2, value));
  if (IsEnum(schema2))
    conditions.push(BuildEnum(stack, context, schema2, value));
  if (IsIf(schema2))
    conditions.push(BuildIf(stack, context, schema2, value));
  if (IsNot(schema2))
    conditions.push(BuildNot(stack, context, schema2, value));
  if (IsAllOf(schema2))
    conditions.push(BuildAllOf(stack, context, schema2, value));
  if (IsAnyOf(schema2))
    conditions.push(BuildAnyOf(stack, context, schema2, value));
  if (IsOneOf(schema2))
    conditions.push(BuildOneOf(stack, context, schema2, value));
  if (IsUnevaluatedItems(schema2))
    conditions.push(exports_emit.Or(exports_emit.Not(exports_emit.IsArray(value)), BuildUnevaluatedItems(stack, context, schema2, value)));
  if (IsUnevaluatedProperties(schema2))
    conditions.push(exports_emit.Or(exports_emit.Not(exports_emit.IsObject(value)), BuildUnevaluatedProperties(stack, context, schema2, value)));
  if (IsRefine(schema2))
    conditions.push(BuildRefine(stack, context, schema2, value));
  const result = exports_emit.ReduceAnd(conditions);
  stack.Pop(schema2);
  return result;
}
function CheckSchemaPushStack(stack, context, schema2, value) {
  return context.Push() && CheckSchema(stack, context, schema2, value) && context.Pop();
}
function CheckSchema(stack, context, schema2, value) {
  stack.Push(schema2);
  const result = IsSchemaBoolean(schema2) ? CheckSchemaBoolean(stack, context, schema2, value) : (!IsType(schema2) || CheckType(stack, context, schema2, value)) && (!(exports_guard.IsObject(value) && !exports_guard.IsArray(value)) || (!IsRequired(schema2) || CheckRequired(stack, context, schema2, value)) && (!IsAdditionalProperties(schema2) || CheckAdditionalProperties(stack, context, schema2, value)) && (!IsDependencies(schema2) || CheckDependencies(stack, context, schema2, value)) && (!IsDependentRequired(schema2) || CheckDependentRequired(stack, context, schema2, value)) && (!IsDependentSchemas(schema2) || CheckDependentSchemas(stack, context, schema2, value)) && (!IsPatternProperties(schema2) || CheckPatternProperties(stack, context, schema2, value)) && (!IsProperties(schema2) || CheckProperties(stack, context, schema2, value)) && (!IsPropertyNames(schema2) || CheckPropertyNames(stack, context, schema2, value)) && (!IsMinProperties(schema2) || CheckMinProperties(stack, context, schema2, value)) && (!IsMaxProperties(schema2) || CheckMaxProperties(stack, context, schema2, value))) && (!exports_guard.IsArray(value) || (!IsAdditionalItems(schema2) || CheckAdditionalItems(stack, context, schema2, value)) && (!IsContains(schema2) || CheckContains(stack, context, schema2, value)) && (!IsItems(schema2) || CheckItems(stack, context, schema2, value)) && (!IsMaxContains(schema2) || CheckMaxContains(stack, context, schema2, value)) && (!IsMaxItems(schema2) || CheckMaxItems(stack, context, schema2, value)) && (!IsMinContains(schema2) || CheckMinContains(stack, context, schema2, value)) && (!IsMinItems(schema2) || CheckMinItems(stack, context, schema2, value)) && (!IsPrefixItems(schema2) || CheckPrefixItems(stack, context, schema2, value)) && (!IsUniqueItems(schema2) || CheckUniqueItems(stack, context, schema2, value))) && (!exports_guard.IsString(value) || (!IsMaxLength4(schema2) || CheckMaxLength(stack, context, schema2, value)) && (!IsMinLength4(schema2) || CheckMinLength(stack, context, schema2, value)) && (!IsFormat(schema2) || CheckFormat(stack, context, schema2, value)) && (!IsPattern(schema2) || CheckPattern(stack, context, schema2, value))) && (!(exports_guard.IsNumber(value) || exports_guard.IsBigInt(value)) || (!IsExclusiveMaximum(schema2) || CheckExclusiveMaximum(stack, context, schema2, value)) && (!IsExclusiveMinimum(schema2) || CheckExclusiveMinimum(stack, context, schema2, value)) && (!IsMaximum(schema2) || CheckMaximum(stack, context, schema2, value)) && (!IsMinimum(schema2) || CheckMinimum(stack, context, schema2, value)) && (!IsMultipleOf2(schema2) || CheckMultipleOf(stack, context, schema2, value))) && (!IsRef(schema2) || CheckRef(stack, context, schema2, value)) && (!IsRecursiveRef(schema2) || CheckRecursiveRef(stack, context, schema2, value)) && (!IsDynamicRef(schema2) || CheckDynamicRef(stack, context, schema2, value)) && (!IsConst(schema2) || CheckConst(stack, context, schema2, value)) && (!IsEnum(schema2) || CheckEnum(stack, context, schema2, value)) && (!IsIf(schema2) || CheckIf(stack, context, schema2, value)) && (!IsNot(schema2) || CheckNot(stack, context, schema2, value)) && (!IsAllOf(schema2) || CheckAllOf(stack, context, schema2, value)) && (!IsAnyOf(schema2) || CheckAnyOf(stack, context, schema2, value)) && (!IsOneOf(schema2) || CheckOneOf(stack, context, schema2, value)) && (!IsUnevaluatedItems(schema2) || (!exports_guard.IsArray(value) || CheckUnevaluatedItems(stack, context, schema2, value))) && (!IsUnevaluatedProperties(schema2) || (!exports_guard.IsObject(value) || CheckUnevaluatedProperties(stack, context, schema2, value))) && (!IsRefine(schema2) || CheckRefine(stack, context, schema2, value));
  stack.Pop(schema2);
  return result;
}
function ErrorSchemaPushStack(stack, context, schemaPath, instancePath, schema2, value) {
  return context.Push() && ErrorSchema(stack, context, schemaPath, instancePath, schema2, value) && context.Pop();
}
function ErrorSchema(stack, context, schemaPath, instancePath, schema2, value) {
  if (context.AtCapacity())
    return false;
  stack.Push(schema2);
  const result = IsSchemaBoolean(schema2) ? ErrorSchemaBoolean(stack, context, schemaPath, instancePath, schema2, value) : !!(+(!IsType(schema2) || ErrorType(stack, context, schemaPath, instancePath, schema2, value)) & +(!(exports_guard.IsObject(value) && !exports_guard.IsArray(value)) || !!(+(!IsRequired(schema2) || ErrorRequired(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsAdditionalProperties(schema2) || ErrorAdditionalProperties(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsDependencies(schema2) || ErrorDependencies(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsDependentRequired(schema2) || ErrorDependentRequired(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsDependentSchemas(schema2) || ErrorDependentSchemas(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsPatternProperties(schema2) || ErrorPatternProperties(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsProperties(schema2) || ErrorProperties(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsPropertyNames(schema2) || ErrorPropertyNames(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMinProperties(schema2) || ErrorMinProperties(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMaxProperties(schema2) || ErrorMaxProperties(stack, context, schemaPath, instancePath, schema2, value)))) & +(!exports_guard.IsArray(value) || !!(+(!IsAdditionalItems(schema2) || ErrorAdditionalItems(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsContains(schema2) || ErrorContains(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsItems(schema2) || ErrorItems(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMaxContains(schema2) || ErrorMaxContains(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMaxItems(schema2) || ErrorMaxItems(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMinContains(schema2) || ErrorMinContains(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMinItems(schema2) || ErrorMinItems(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsPrefixItems(schema2) || ErrorPrefixItems(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsUniqueItems(schema2) || ErrorUniqueItems(stack, context, schemaPath, instancePath, schema2, value)))) & +(!exports_guard.IsString(value) || !!(+(!IsMaxLength4(schema2) || ErrorMaxLength(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMinLength4(schema2) || ErrorMinLength(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsFormat(schema2) || ErrorFormat(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsPattern(schema2) || ErrorPattern(stack, context, schemaPath, instancePath, schema2, value)))) & +(!(exports_guard.IsNumber(value) || exports_guard.IsBigInt(value)) || !!(+(!IsExclusiveMaximum(schema2) || ErrorExclusiveMaximum(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsExclusiveMinimum(schema2) || ErrorExclusiveMinimum(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMaximum(schema2) || ErrorMaximum(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMinimum(schema2) || ErrorMinimum(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsMultipleOf2(schema2) || ErrorMultipleOf(stack, context, schemaPath, instancePath, schema2, value)))) & +(!IsRef(schema2) || ErrorRef(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsRecursiveRef(schema2) || ErrorRecursiveRef(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsDynamicRef(schema2) || ErrorDynamicRef(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsConst(schema2) || ErrorConst(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsEnum(schema2) || ErrorEnum(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsIf(schema2) || ErrorIf(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsNot(schema2) || ErrorNot(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsAllOf(schema2) || ErrorAllOf(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsAnyOf(schema2) || ErrorAnyOf(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsOneOf(schema2) || ErrorOneOf(stack, context, schemaPath, instancePath, schema2, value)) & +(!IsUnevaluatedItems(schema2) || (!exports_guard.IsArray(value) || ErrorUnevaluatedItems(stack, context, schemaPath, instancePath, schema2, value))) & +(!IsUnevaluatedProperties(schema2) || (!exports_guard.IsObject(value) || ErrorUnevaluatedProperties(stack, context, schemaPath, instancePath, schema2, value)))) && (!IsRefine(schema2) || ErrorRefine(stack, context, schemaPath, instancePath, schema2, value));
  stack.Pop(schema2);
  return result;
}

// typebox/build/schema/engine/_functions.mjs
var index2 = [0];
var names = new Map;
var funcs = new Map;
function NextName() {
  return `${index2[0]++}`;
}
function CreateName(schema2, href) {
  if (!names.has(schema2))
    names.set(schema2, new Map);
  const hrefs = names.get(schema2);
  if (hrefs.has(href))
    return hrefs.get(href);
  const name = NextName();
  hrefs.set(href, name);
  return name;
}
function CreateCallExpression(context, _schema, name, value) {
  return context.UseUnevaluated() ? exports_emit.Call(`check_${name}`, ["context", value]) : exports_emit.Call(`check_${name}`, [value]);
}
function CreateFunctionExpression(stack, context, schema2, name) {
  const expression = BuildSchema(stack, context, schema2, "value");
  return context.UseUnevaluated() ? exports_emit.ConstDeclaration(`check_${name}`, exports_emit.ArrowFunction(["context", "value"], expression)) : exports_emit.ConstDeclaration(`check_${name}`, exports_emit.ArrowFunction(["value"], expression));
}
function ResetFunctions() {
  index2[0] = 0;
  names.clear();
  funcs.clear();
}
function GetFunctions() {
  return [...funcs.values()];
}
function CreateFunction(stack, context, schema2, value) {
  const name = CreateName(schema2, stack.LexicalBaseURL());
  const call = CreateCallExpression(context, schema2, name, value);
  if (funcs.has(name))
    return call;
  funcs.set(name, "");
  funcs.set(name, CreateFunctionExpression(stack, context, schema2, name));
  return call;
}
// typebox/build/schema/resolve/resolve.mjs
var exports_resolve = {};
__export(exports_resolve, {
  Resource: () => Resource,
  ResolveRef: () => ResolveRef,
  ResolveRecursiveRef: () => ResolveRecursiveRef,
  ResolveDynamicRef: () => ResolveDynamicRef,
  Ref: () => Ref,
  DynamicRef: () => DynamicRef,
  DefaultBase: () => DefaultBase,
  Base: () => Base
});
// typebox/build/schema/pointer/pointer.mjs
var exports_pointer = {};
__export(exports_pointer, {
  Set: () => Set4,
  Indices: () => Indices,
  Has: () => Has2,
  Get: () => Get3,
  Delete: () => Delete
});
function AssertNotRoot(indices) {
  if (indices.length === 0)
    throw Error("Cannot set root");
}
function AssertCanSet(value) {
  if (!exports_guard.IsObject(value))
    throw Error("Cannot set value");
}
function AssertIndex(index3) {
  if (exports_guard.IsUnsafePropertyKey(index3))
    throw Error("Pointer contains unsafe property key");
}
function AssertIndices(indices) {
  for (const index3 of indices)
    AssertIndex(index3);
}
function IsNumericIndex(index3) {
  return /^(0|[1-9]\d*)$/.test(index3);
}
function TakeIndexRight(indices) {
  return [
    indices.slice(0, indices.length - 1),
    indices.slice(indices.length - 1)[0]
  ];
}
function HasIndex(index3, value) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, index3);
}
function GetIndex(index3, value) {
  return exports_guard.IsObject(value) && !exports_guard.IsUnsafePropertyKey(index3) ? value[index3] : undefined;
}
function GetIndices(indices, value) {
  return indices.reduce((value2, index3) => GetIndex(index3, value2), value);
}
function Indices(pointer) {
  if (exports_guard.IsEqual(pointer.length, 0))
    return [];
  const indices = pointer.split("/").map((index3) => index3.replace(/~1/g, "/").replace(/~0/g, "~"));
  return indices.length > 0 && indices[0] === "" ? indices.slice(1) : indices;
}
function Has2(value, pointer) {
  let current = value;
  return Indices(pointer).every((index3) => {
    if (!HasIndex(index3, current))
      return false;
    current = current[index3];
    return true;
  });
}
function Get3(value, pointer) {
  const indices = Indices(pointer);
  return GetIndices(indices, value);
}
function Set4(value, pointer, next) {
  const indices = Indices(pointer);
  AssertNotRoot(indices);
  AssertIndices(indices);
  const [head, index3] = TakeIndexRight(indices);
  const parent = GetIndices(head, value);
  AssertCanSet(parent);
  parent[index3] = next;
  return value;
}
function Delete(value, pointer) {
  const indices = Indices(pointer);
  AssertNotRoot(indices);
  AssertIndices(indices);
  const [head, index3] = TakeIndexRight(indices);
  const parent = GetIndices(head, value);
  AssertCanSet(parent);
  if (exports_guard.IsArray(parent) && IsNumericIndex(index3)) {
    parent.splice(+index3, 1);
  } else {
    delete parent[index3];
  }
  return value;
}
// typebox/build/schema/resolve/resolve.mjs
var DefaultBase = "https://json-schema.org";
function FindDynamicAnchor(schema2, name) {
  if (exports_guard.IsObject(schema2) && IsDynamicAnchor(schema2) && exports_guard.IsEqual(schema2.$dynamicAnchor, name)) {
    return schema2;
  }
  if (exports_guard.IsObject(schema2)) {
    for (const key of exports_guard.Keys(schema2)) {
      const result = FindDynamicAnchor(schema2[key], name);
      if (result)
        return result;
    }
  }
  return;
}
function FindBase(schema2, base, target) {
  if (exports_guard.IsEqual(schema2, target))
    return base.href;
  const nextBase = IsSchemaObject(schema2) && IsId(schema2) ? new URL(schema2.$id, base.href) : base;
  if (exports_guard.IsArray(schema2)) {
    for (const item of schema2) {
      const result = FindBase(item, nextBase, target);
      if (!exports_guard.IsUndefined(result))
        return result;
    }
  } else if (exports_guard.IsObject(schema2)) {
    for (const key of exports_guard.Keys(schema2)) {
      const result = FindBase(schema2[key], nextBase, target);
      if (!exports_guard.IsUndefined(result))
        return result;
    }
  }
  return;
}
function MatchId(schema2, base, ref2) {
  if (exports_guard.IsEqual(schema2.$id, ref2.hash))
    return schema2;
  const absoluteRef = new URL(ref2.href, base.href);
  if (exports_guard.IsEqual(base.pathname, absoluteRef.pathname))
    return ref2.hash.startsWith("#") ? MatchHash(schema2, ref2) : schema2;
  return;
}
function MatchAnchor(schema2, base, ref2) {
  const absoluteAnchor = new URL(`#${schema2.$anchor}`, base.href);
  const absoluteRef = new URL(ref2.href, base.href);
  return exports_guard.IsEqual(absoluteAnchor.href, absoluteRef.href) ? schema2 : undefined;
}
function MatchDynamicAnchor(schema2, base, ref2) {
  const absoluteAnchor = new URL(`#${schema2.$dynamicAnchor}`, base.href);
  const absoluteRef = new URL(ref2.href, base.href);
  const isMatch = exports_guard.IsEqual(absoluteAnchor.href, absoluteRef.href);
  return isMatch ? schema2 : undefined;
}
function MatchHash(schema2, ref2) {
  if (ref2.href.endsWith("#"))
    return schema2;
  if (!ref2.hash.startsWith("#"))
    return;
  const fragment = decodeURIComponent(ref2.hash.slice(1));
  if (!fragment.startsWith("/"))
    return;
  const result = exports_pointer.Get(schema2, fragment);
  return result;
}
function Match2(schema2, base, ref2) {
  if (IsId(schema2)) {
    const result = MatchId(schema2, base, ref2);
    if (!exports_guard.IsUndefined(result))
      return result;
  }
  if (IsAnchor(schema2)) {
    const result = MatchAnchor(schema2, base, ref2);
    if (!exports_guard.IsUndefined(result))
      return result;
  }
  if (IsDynamicAnchor(schema2)) {
    const result = MatchDynamicAnchor(schema2, base, ref2);
    if (!exports_guard.IsUndefined(result))
      return result;
  }
  return MatchHash(schema2, ref2);
}
function FromArray2(schema2, base, ref2) {
  return schema2.reduce((result, item) => {
    const match = FromValue2(item, base, ref2);
    return !exports_guard.IsUndefined(match) ? match : result;
  }, undefined);
}
function SkipProperty(key) {
  return exports_guard.IsEqual(key, "const") || exports_guard.IsEqual(key, "enum");
}
function FromObject2(schema2, base, ref2) {
  return exports_guard.Keys(schema2).reduce((result, key) => {
    if (SkipProperty(key))
      return result;
    const match = FromValue2(schema2[key], base, ref2);
    return !exports_guard.IsUndefined(match) ? match : result;
  }, undefined);
}
function FromValue2(schema2, base, ref2) {
  const nextBase = IsSchemaObject(schema2) && IsId(schema2) ? new URL(schema2.$id, base.href) : base;
  if (IsSchemaObject(schema2)) {
    const result = Match2(schema2, nextBase, ref2);
    if (!exports_guard.IsUndefined(result))
      return result;
  }
  if (exports_guard.IsArray(schema2))
    return FromArray2(schema2, nextBase, ref2);
  if (exports_guard.IsObject(schema2))
    return FromObject2(schema2, nextBase, ref2);
  return;
}
function Base(schema2, base, target) {
  return FindBase(schema2, new URL(base || ".", DefaultBase), target);
}
function Resource(context, schema2, base, ref2) {
  const result = Ref(context, schema2, base, ref2, false);
  return IsSchemaObject(result) && IsId(result) ? result : undefined;
}
function CanonicalHref(url) {
  return url.href.split("#")[0];
}
function RefContext(context, ref2) {
  return exports_guard.HasPropertyKey(context, ref2) ? context[ref2] : undefined;
}
function RefLocal(schema2, base, ref2) {
  return FromValue2(schema2, base, ref2);
}
function RefRemote(context, base, ref2) {
  const canonicalHref = CanonicalHref(ref2);
  if (exports_guard.IsEqual(canonicalHref, CanonicalHref(base)))
    return;
  if (!exports_guard.HasPropertyKey(context, canonicalHref))
    return;
  const remoteSchema = context[canonicalHref];
  const remoteBase = IsSchemaObject(remoteSchema) && IsId(remoteSchema) ? new URL(remoteSchema.$id, canonicalHref) : new URL(canonicalHref);
  const result = exports_guard.IsEqual(ref2.hash, "") ? remoteSchema : FromValue2(remoteSchema, remoteBase, ref2);
  return result;
}
function LegacyRetrievedResource(root, lexicalSchema, referenceBase, ref2, schema2) {
  if (!ref2.$ref.startsWith("#"))
    return;
  if (exports_guard.HasPropertyKey(root, "$schema"))
    return;
  const targetBase = Base(lexicalSchema, referenceBase, schema2);
  if (exports_guard.IsUndefined(targetBase) || exports_guard.IsEqual(targetBase, referenceBase))
    return;
  return { target: schema2, base: targetBase, root: lexicalSchema };
}
function RemoteRetrievedResource(context, canonical, schema2) {
  const remoteRoot = context[canonical];
  if (!IsSchemaObject(remoteRoot))
    return;
  return { target: schema2, base: canonical, root: remoteRoot };
}
function FindRetrievedResource(stackframe, ref2, schema2, canonical, isRemote) {
  const remote = isRemote ? RemoteRetrievedResource(stackframe.context, canonical, schema2) : undefined;
  if (!exports_guard.IsUndefined(remote))
    return remote;
  return LegacyRetrievedResource(stackframe.root, stackframe.lexicalSchema, stackframe.referenceBase, ref2, schema2);
}
function FindResolvedResource(context, root, referenceBase, canonical, schema2, ids) {
  if (IsId(schema2))
    return;
  const resource = Resource(context, root, referenceBase, canonical);
  if (!resource || ids.includes(resource))
    return;
  return { target: schema2, resource };
}
function Ref(remotes, schema2, base, ref2, applySchemaId = true) {
  const initialBase = new URL(base || ".", DefaultBase);
  const resolvedBase = applySchemaId && IsId(schema2) ? new URL(schema2.$id, initialBase) : initialBase;
  const initialRef = new URL(ref2, resolvedBase.href);
  return RefContext(remotes, ref2) ?? RefLocal(schema2, resolvedBase, initialRef) ?? RefRemote(remotes, resolvedBase, initialRef);
}
function DynamicRef(context, root, base, schema2, dynamicRef2, dynamicAnchors) {
  const initialBase = new URL(base || ".", DefaultBase);
  const fragmentRoot = dynamicRef2.$dynamicRef.startsWith("#") ? schema2 : root;
  const fragmentTarget = Ref(context, fragmentRoot, base, dynamicRef2.$dynamicRef, false);
  if (exports_guard.IsUndefined(fragmentTarget)) {
    const fragment2 = new URL(dynamicRef2.$dynamicRef, initialBase).hash;
    if (!fragment2.startsWith("#/") && fragment2.startsWith("#")) {
      const name = decodeURIComponent(fragment2.slice(1));
      const anchorTarget2 = dynamicAnchors.find((anchor2) => exports_guard.IsEqual(anchor2.$dynamicAnchor, name)) ?? FindDynamicAnchor(root, name);
      return anchorTarget2;
    }
    return;
  }
  if (!IsSchemaObject(fragmentTarget) || !IsDynamicAnchor(fragmentTarget))
    return fragmentTarget;
  const fragment = new URL(dynamicRef2.$dynamicRef, initialBase).hash;
  if (fragment.startsWith("#/"))
    return fragmentTarget;
  const anchorTarget = dynamicAnchors.find((anchor2) => exports_guard.IsEqual(anchor2.$dynamicAnchor, fragmentTarget.$dynamicAnchor));
  return anchorTarget ?? fragmentTarget;
}
function ResolveRef(stackframe, ref2) {
  const source = stackframe.inRetrievedFrame ? stackframe.lexicalSchema : stackframe.root;
  const refRoot = ref2.$ref.startsWith("#") ? stackframe.lexicalSchema : source;
  const schema2 = Ref(stackframe.context, refRoot, stackframe.referenceBase, ref2.$ref, false);
  if (!schema2 || !IsSchemaObject(schema2))
    return { schema: schema2 };
  const canonical = new URL(ref2.$ref, stackframe.referenceBase).href.split("#")[0];
  const isRemote = !exports_guard.IsEqual(canonical, stackframe.resourceBase);
  const retrievedResource = FindRetrievedResource(stackframe, ref2, schema2, canonical, isRemote);
  const resolvedResource = isRemote ? FindResolvedResource(stackframe.context, stackframe.root, stackframe.referenceBase, canonical, schema2, stackframe.ids) : undefined;
  return { schema: schema2, retrievedResource, resolvedResource };
}
function ResolveRecursiveRef(stackframe, recursiveRef2) {
  const refRoot = IsRecursiveAnchorTrue(stackframe.lexicalSchema) ? stackframe.recursiveAnchors[0] : stackframe.lexicalSchema;
  return Ref(stackframe.context, refRoot, stackframe.lexicalBase, recursiveRef2.$recursiveRef, false);
}
function ResolveDynamicRef(stackframe, dynamicRef2) {
  return DynamicRef(stackframe.context, stackframe.root, stackframe.lexicalBase, stackframe.lexicalSchema, dynamicRef2, stackframe.dynamicAnchors);
}
// typebox/build/schema/engine/_stack.mjs
var __classPrivateFieldGet = function(receiver, state2, kind, f) {
  if (kind === "a" && !f)
    throw new TypeError("Private accessor was defined without a getter");
  if (typeof state2 === "function" ? receiver !== state2 || !f : !state2.has(receiver))
    throw new TypeError("Cannot read private member from an object whose class did not declare it");
  return kind === "m" ? f : kind === "a" ? f.call(receiver) : f ? f.value : state2.get(receiver);
};
var _Stack_instances;
var _Stack_StackFrame;
var _Stack_ApplyRefResult;
var _Stack_BuildBase;
var _Stack_ResourceBaseURL;
var _Stack_ReferenceBaseURL;
var _Stack_LexicalSchema;
var _Stack_RegisterResourceAnchorArray;
var _Stack_UnregisterResourceAnchorArray;
var _Stack_RegisterResourceAnchors;
var _Stack_UnregisterResourceAnchors;
var _Stack_RegisterResource;
var _Stack_UnregisterResource;
var _Stack_EnterResolvedResource;
var _Stack_ExitResolvedResource;

class Stack {
  constructor(context, schema2) {
    _Stack_instances.add(this);
    this.context = context;
    this.schema = schema2;
    this.ids = [];
    this.resourceIds = [];
    this.anchors = [];
    this.recursiveAnchors = [];
    this.dynamicAnchors = [];
    this.retrievedResources = new Map;
    this.retrievedFrames = [];
    this.resolvedResources = new Map;
    this.pendingResource = true;
  }
  LexicalBaseURL() {
    return __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_BuildBase).call(this, this.ids);
  }
  Push(schema2) {
    if (!IsSchemaObject(schema2))
      return;
    if (IsId(schema2))
      __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_RegisterResource).call(this, schema2);
    if (IsAnchor(schema2))
      this.anchors.push(schema2);
    if (IsRecursiveAnchorTrue(schema2))
      this.recursiveAnchors.push(schema2);
    if (IsDynamicAnchor(schema2))
      this.dynamicAnchors.push(schema2);
    const retrievedResource = this.retrievedResources.get(schema2);
    if (retrievedResource) {
      this.retrievedFrames.push({
        schema: retrievedResource.root,
        base: retrievedResource.base,
        idDepth: this.ids.length,
        resourceDepth: this.resourceIds.length
      });
    }
  }
  Pop(schema2) {
    if (!IsSchemaObject(schema2))
      return;
    if (IsId(schema2))
      __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_UnregisterResource).call(this, schema2);
    if (IsAnchor(schema2))
      this.anchors.pop();
    if (IsRecursiveAnchorTrue(schema2))
      this.recursiveAnchors.pop();
    if (IsDynamicAnchor(schema2))
      this.dynamicAnchors.pop();
    if (this.retrievedResources.has(schema2))
      this.retrievedFrames.pop();
    __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_ExitResolvedResource).call(this, schema2);
  }
  Ref(ref2) {
    const result = exports_resolve.ResolveRef(__classPrivateFieldGet(this, _Stack_instances, "m", _Stack_StackFrame).call(this), ref2);
    __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_ApplyRefResult).call(this, result);
    return result.schema;
  }
  RecursiveRef(recursiveRef2) {
    const result = exports_resolve.ResolveRecursiveRef(__classPrivateFieldGet(this, _Stack_instances, "m", _Stack_StackFrame).call(this), recursiveRef2);
    if (result)
      this.pendingResource = true;
    return result;
  }
  DynamicRef(dynamicRef2) {
    const result = exports_resolve.ResolveDynamicRef(__classPrivateFieldGet(this, _Stack_instances, "m", _Stack_StackFrame).call(this), dynamicRef2);
    if (result)
      this.pendingResource = true;
    return result;
  }
}
_Stack_instances = new WeakSet, _Stack_StackFrame = function _Stack_StackFrame2() {
  return {
    context: this.context,
    root: this.schema,
    ids: this.ids,
    lexicalSchema: __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_LexicalSchema).call(this),
    lexicalBase: this.LexicalBaseURL(),
    referenceBase: __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_ReferenceBaseURL).call(this),
    resourceBase: __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_ResourceBaseURL).call(this),
    recursiveAnchors: this.recursiveAnchors,
    dynamicAnchors: this.dynamicAnchors,
    inRetrievedFrame: this.retrievedFrames.length > 0
  };
}, _Stack_ApplyRefResult = function _Stack_ApplyRefResult2(result) {
  if (!exports_guard.IsUndefined(result.schema))
    this.pendingResource = true;
  if (!exports_guard.IsUndefined(result.resolvedResource)) {
    __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_EnterResolvedResource).call(this, result.resolvedResource.target, result.resolvedResource.resource);
  }
  if (!exports_guard.IsUndefined(result.retrievedResource)) {
    this.retrievedResources.set(result.retrievedResource.target, {
      base: result.retrievedResource.base,
      root: result.retrievedResource.root
    });
  }
}, _Stack_BuildBase = function _Stack_BuildBase2(stack) {
  const frame = this.retrievedFrames[this.retrievedFrames.length - 1];
  const base = frame ? new URL(frame.base) : new URL(exports_resolve.DefaultBase);
  const scoped = frame ? stack.slice(frame.idDepth) : stack;
  return scoped.reduce((result, schema2) => new URL(schema2.$id, result), base).href;
}, _Stack_ResourceBaseURL = function _Stack_ResourceBaseURL2() {
  const frame = this.retrievedFrames[this.retrievedFrames.length - 1];
  if (!frame)
    return __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_BuildBase).call(this, this.resourceIds);
  return this.resourceIds.slice(frame.resourceDepth).reduce((result, schema2) => new URL(schema2.$id, result), new URL(frame.base)).href;
}, _Stack_ReferenceBaseURL = function _Stack_ReferenceBaseURL2() {
  if (this.retrievedFrames.length > 0)
    return __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_ResourceBaseURL).call(this);
  const lexical = this.ids[this.ids.length - 1];
  if (lexical && !/^[A-Za-z][A-Za-z0-9+.-]*:/.test(lexical.$id))
    return this.LexicalBaseURL();
  return __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_ResourceBaseURL).call(this);
}, _Stack_LexicalSchema = function _Stack_LexicalSchema2() {
  const frame = this.retrievedFrames[this.retrievedFrames.length - 1];
  if (frame)
    return this.ids.length > frame.idDepth ? this.ids[this.ids.length - 1] : frame.schema;
  return this.ids.length > 0 ? this.ids[this.ids.length - 1] : this.schema;
}, _Stack_RegisterResourceAnchorArray = function _Stack_RegisterResourceAnchorArray2(schema2) {
  schema2.forEach((schema3) => __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_RegisterResourceAnchors).call(this, schema3, false));
}, _Stack_UnregisterResourceAnchorArray = function _Stack_UnregisterResourceAnchorArray2(schema2) {
  schema2.forEach((schema3) => __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_UnregisterResourceAnchors).call(this, schema3, false));
}, _Stack_RegisterResourceAnchors = function _Stack_RegisterResourceAnchors2(schema2, isRoot = true) {
  if (IsSchemaBoolean(schema2))
    return;
  if (exports_guard.IsArray(schema2))
    return __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_RegisterResourceAnchorArray).call(this, schema2);
  if (!IsSchemaObject(schema2))
    return;
  const current = schema2;
  if (!isRoot && IsId(current))
    return;
  if (!isRoot && IsDynamicAnchor(current))
    this.dynamicAnchors.push(current);
  for (const key of exports_guard.Keys(current))
    __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_RegisterResourceAnchors2).call(this, current[key], false);
}, _Stack_UnregisterResourceAnchors = function _Stack_UnregisterResourceAnchors2(schema2, isRoot = true) {
  if (IsSchemaBoolean(schema2))
    return;
  if (exports_guard.IsArray(schema2))
    return __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_UnregisterResourceAnchorArray).call(this, schema2);
  if (!IsSchemaObject(schema2))
    return;
  const current = schema2;
  if (!isRoot && IsId(current))
    return;
  if (!isRoot && IsDynamicAnchor(current))
    this.dynamicAnchors.pop();
  for (const key of exports_guard.Keys(current))
    __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_UnregisterResourceAnchors2).call(this, current[key], false);
}, _Stack_RegisterResource = function _Stack_RegisterResource2(schema2) {
  this.ids.push(schema2);
  const isResource = this.pendingResource;
  this.pendingResource = false;
  if (isResource)
    this.resourceIds.push(schema2);
  __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_RegisterResourceAnchors).call(this, schema2, true);
}, _Stack_UnregisterResource = function _Stack_UnregisterResource2(schema2) {
  this.ids.pop();
  const isResource = this.resourceIds.length > 0 && exports_guard.IsEqual(this.resourceIds[this.resourceIds.length - 1], schema2);
  if (isResource)
    this.resourceIds.pop();
  __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_UnregisterResourceAnchors).call(this, schema2, true);
}, _Stack_EnterResolvedResource = function _Stack_EnterResolvedResource2(target, resource) {
  __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_RegisterResource).call(this, resource);
  this.resolvedResources.set(target, resource);
}, _Stack_ExitResolvedResource = function _Stack_ExitResolvedResource2(target) {
  if (!this.resolvedResources.has(target))
    return;
  const resource = this.resolvedResources.get(target);
  __classPrivateFieldGet(this, _Stack_instances, "m", _Stack_UnregisterResource).call(this, resource);
  this.resolvedResources.delete(target);
};
// typebox/build/system/environment/environment.mjs
var exports_environment = {};
__export(exports_environment, {
  Evaluate: () => Evaluate,
  CanEvaluate: () => CanEvaluate
});

// typebox/build/system/environment/evaluate.mjs
var supported = undefined;
function TryEvaluate() {
  try {
    Evaluate("null")();
    return true;
  } catch {
    return false;
  }
}
function CanEvaluate() {
  if (exports_guard.IsUndefined(supported))
    supported = TryEvaluate();
  return supported && exports_settings.Get().useAcceleration;
}
function Evaluate(...args) {
  return new globalThis.Function(...args);
}
// typebox/build/system/locale/en_US.mjs
function en_US(error) {
  switch (error.keyword) {
    case "additionalProperties":
      return "must not have additional properties";
    case "anyOf":
      return "must match a schema in anyOf";
    case "boolean":
      return "schema is false";
    case "const":
      return "must be equal to constant";
    case "contains":
      return "must contain at least 1 valid item";
    case "dependencies":
      return `must have properties ${error.params.dependencies.join(", ")} when property ${error.params.property} is present`;
    case "dependentRequired":
      return `must have properties ${error.params.dependencies.join(", ")} when property ${error.params.property} is present`;
    case "enum":
      return "must be equal to one of the allowed values";
    case "exclusiveMaximum":
      return `must be ${error.params.comparison} ${error.params.limit}`;
    case "exclusiveMinimum":
      return `must be ${error.params.comparison} ${error.params.limit}`;
    case "format":
      return `must match format "${error.params.format}"`;
    case "if":
      return `must match "${error.params.failingKeyword}" schema`;
    case "maxItems":
      return `must not have more than ${error.params.limit} items`;
    case "maxLength":
      return `must not have more than ${error.params.limit} characters`;
    case "maxProperties":
      return `must not have more than ${error.params.limit} properties`;
    case "maximum":
      return `must be ${error.params.comparison} ${error.params.limit}`;
    case "minItems":
      return `must not have fewer than ${error.params.limit} items`;
    case "minLength":
      return `must not have fewer than ${error.params.limit} characters`;
    case "minProperties":
      return `must not have fewer than ${error.params.limit} properties`;
    case "minimum":
      return `must be ${error.params.comparison} ${error.params.limit}`;
    case "multipleOf":
      return `must be multiple of ${error.params.multipleOf}`;
    case "not":
      return "must not be valid";
    case "oneOf":
      return "must match exactly one schema in oneOf";
    case "pattern":
      return `must match pattern "${error.params.pattern}"`;
    case "propertyNames":
      return `property names ${error.params.propertyNames.join(", ")} are invalid`;
    case "required":
      return `must have required properties ${error.params.requiredProperties.join(", ")}`;
    case "type":
      return typeof error.params.type === "string" ? `must be ${error.params.type}` : `must be either ${error.params.type.join(" or ")}`;
    case "unevaluatedItems":
      return "must not have unevaluated items";
    case "unevaluatedProperties":
      return "must not have unevaluated properties";
    case "uniqueItems":
      return `must not have duplicate items`;
    case "~refine":
      return error.params.message;
    default:
      return "an unknown validation error occurred";
  }
}

// typebox/build/system/locale/_config.mjs
var locale = en_US;
function Get4() {
  return locale;
}
// typebox/build/system/memory/memory.mjs
var exports_memory = {};
__export(exports_memory, {
  Update: () => Update,
  Metrics: () => Metrics,
  Discard: () => Discard,
  Create: () => Create,
  Clone: () => Clone,
  Assign: () => Assign
});

// typebox/build/system/memory/metrics.mjs
var Metrics = {
  assign: 0,
  create: 0,
  clone: 0,
  discard: 0,
  update: 0
};

// typebox/build/system/memory/freeze.mjs
function Freeze(value) {
  return exports_settings.Get().immutableTypes ? Object.freeze(value) : value;
}

// typebox/build/system/memory/assign.mjs
function Assign(left, right) {
  Metrics.assign += 1;
  return Freeze({ ...left, ...right });
}
// typebox/build/system/memory/clone.mjs
function FromClassInstance(value) {
  return value;
}
function IsSchemaObject2(value) {
  return exports_guard.HasPropertyKey(value, "~kind") || exports_guard.HasPropertyKey(value, "~unsafe");
}
function FromSchemaObject(value) {
  const result = {};
  for (const key of exports_guard.Keys(value)) {
    if (exports_guard.IsUnsafePropertyKey(key))
      continue;
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    descriptor.value = FromValue3(descriptor.value);
    if (exports_guard.IsEqual(descriptor.enumerable, true)) {
      result[key] = descriptor.value;
    } else {
      Object.defineProperty(result, key, descriptor);
    }
  }
  return result;
}
function FromPlainObject(value) {
  const result = {};
  for (const key of exports_guard.Keys(value)) {
    if (exports_guard.IsUnsafePropertyKey(key))
      continue;
    result[key] = FromValue3(value[key]);
  }
  for (const key of exports_guard.Symbols(value)) {
    result[key] = FromValue3(value[key]);
  }
  return result;
}
function FromObject3(value) {
  return exports_guard.IsClassInstance(value) ? FromClassInstance(value) : IsSchemaObject2(value) ? FromSchemaObject(value) : FromPlainObject(value);
}
function FromArray3(value) {
  return value.map((element) => FromValue3(element));
}
function FromTypedArray(value) {
  return value.slice();
}
function FromRegExp2(value) {
  return new RegExp(value.source, value.flags);
}
function FromMap(value) {
  return new Map(FromValue3([...value.entries()]));
}
function FromSet(value) {
  return new Set(FromValue3([...value.values()]));
}
function FromValue3(value) {
  return exports_globals.IsTypeArray(value) ? FromTypedArray(value) : exports_globals.IsRegExp(value) ? FromRegExp2(value) : exports_globals.IsMap(value) ? FromMap(value) : exports_globals.IsSet(value) ? FromSet(value) : exports_guard.IsArray(value) ? FromArray3(value) : exports_guard.IsObject(value) ? FromObject3(value) : value;
}
function Clone(value) {
  Metrics.clone += 1;
  return FromValue3(value);
}
// typebox/build/system/memory/create.mjs
function MergeHidden(left, right) {
  for (const key of Object.keys(right)) {
    Object.defineProperty(left, key, {
      configurable: true,
      writable: true,
      enumerable: false,
      value: right[key]
    });
  }
  return left;
}
function Merge(left, right) {
  return { ...left, ...right };
}
function Create(hidden, enumerable, options = {}) {
  Metrics.create += 1;
  const withOptions = Merge(enumerable, options);
  const withHidden = exports_settings.Get().enumerableKind ? Merge(withOptions, hidden) : MergeHidden(withOptions, hidden);
  return Freeze(withHidden);
}
// typebox/build/system/memory/discard.mjs
function Discard(value, propertyKeys) {
  Metrics.discard += 1;
  const result = {};
  for (const key of exports_guard.Keys(value)) {
    if (propertyKeys.includes(key))
      continue;
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    descriptor.value = Clone(descriptor.value);
    Object.defineProperty(result, key, descriptor);
  }
  return Freeze(result);
}
// typebox/build/system/memory/update.mjs
function Update(current, hidden, enumerable) {
  Metrics.update += 1;
  const settings2 = exports_settings.Get();
  const result = Clone(current);
  for (const key of Object.keys(hidden)) {
    Object.defineProperty(result, key, {
      configurable: true,
      writable: true,
      enumerable: settings2.enumerableKind,
      value: hidden[key]
    });
  }
  for (const key of Object.keys(enumerable)) {
    Object.defineProperty(result, key, {
      configurable: true,
      enumerable: true,
      writable: true,
      value: enumerable[key]
    });
  }
  return Freeze(result);
}
// typebox/build/schema/intern/intern.mjs
var registry = new Map;
var resolved = new Map;
// typebox/build/schema/build.mjs
function CreateCode(build) {
  const functions = build.Functions().join(`;
`);
  const statements = build.UseUnevaluated() ? ["const context = new CheckContext({}, {})", `return ${build.Entry()}`] : [`return ${build.Entry()}`];
  return `${functions}; return (value) => { ${statements.join("; ")} }`;
}
function CreateEvaluatedCheck(build, code) {
  const factory = exports_environment.Evaluate("CheckContext", "Guard", "Format", "Hashing", build.External().identifier, code);
  return factory(CheckContext, exports_guard, exports_format, exports_hash, build.External().variables);
}
function CreateDynamicCheck(build) {
  const stack = new Stack(build.Context(), build.Schema());
  const context = new CheckContext;
  return (value) => CheckSchema(stack, context, build.Schema(), value);
}
function CreateCheck(build, code) {
  return exports_environment.CanEvaluate() ? CreateEvaluatedCheck(build, code) : CreateDynamicCheck(build);
}

class EvaluateResult {
  constructor(isAccelerated, code, check) {
    this.isAccelerated = isAccelerated;
    this.code = code;
    this.check = check;
  }
  IsAccelerated() {
    return this.isAccelerated;
  }
  Code() {
    return this.code;
  }
  Check(value) {
    return this.check(value);
  }
}

class BuildResult {
  constructor(context, schema3, external, functions, entry, useUnevaluated) {
    this.context = context;
    this.schema = schema3;
    this.external = external;
    this.functions = functions;
    this.entry = entry;
    this.useUnevaluated = useUnevaluated;
  }
  Context() {
    return this.context;
  }
  Schema() {
    return this.schema;
  }
  UseUnevaluated() {
    return this.useUnevaluated;
  }
  External() {
    return this.external;
  }
  Functions() {
    return this.functions;
  }
  Entry() {
    return this.entry;
  }
  Evaluate() {
    const code = CreateCode(this);
    const check = CreateCheck(this, code);
    return new EvaluateResult(exports_environment.CanEvaluate(), code, check);
  }
}
function Build(...args) {
  const [context, schema3] = exports_arguments.Match(args, {
    2: (context2, schema4) => [context2, schema4],
    1: (schema4) => [{}, schema4]
  });
  ResetExternal();
  ResetFunctions();
  const stack = new Stack(context, schema3);
  const build = new BuildContext(HasUnevaluated(context, schema3));
  const call = CreateFunction(stack, build, schema3, "value");
  const functions = GetFunctions();
  const externals = GetExternal();
  return new BuildResult(context, schema3, externals, functions, call, build.UseUnevaluated());
}
// typebox/build/schema/errors.mjs
function Errors(...args) {
  const [context, schema3, value] = exports_arguments.Match(args, {
    3: (context2, schema4, value2) => [context2, schema4, value2],
    2: (schema4, value2) => [{}, schema4, value2]
  });
  const stack = new Stack(context, schema3);
  const errorContext = new ErrorContext;
  const result = ErrorSchema(stack, errorContext, "#", "", schema3, value);
  const errors = errorContext.GetErrors();
  const locale3 = Get4();
  const localized = errors.map((error) => ({ ...error, message: locale3(error) }));
  return [result, localized];
}

// typebox/build/schema/check.mjs
function Check(...args) {
  const [context, schema3, value] = exports_arguments.Match(args, {
    3: (context2, schema4, value2) => [context2, schema4, value2],
    2: (schema4, value2) => [{}, schema4, value2]
  });
  const stack = new Stack(context, schema3);
  const checkContext = new CheckContext;
  return CheckSchema(stack, checkContext, schema3, value);
}
// typebox/build/value/check/check.mjs
function Check2(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  return Check(context, type3, value);
}
// typebox/build/value/errors/errors.mjs
function Errors2(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  const [_, errors2] = Errors(context, type3, value);
  return errors2;
}
// typebox/build/value/assert/assert.mjs
class AssertError extends Error {
  constructor(source, value, errors3) {
    super(source);
    Object.defineProperty(this, "cause", {
      value: { source, errors: errors3, value },
      writable: false,
      configurable: false,
      enumerable: false
    });
  }
}
function Assert(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  const check3 = Check2(context, type3, value);
  if (!check3)
    throw new AssertError("Assert", value, Errors2(context, type3, value));
}
// typebox/build/type/types/schema.mjs
function IsKind(value, kind) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, "~kind") && exports_guard.IsEqual(value["~kind"], kind);
}
function IsSchema2(value) {
  return exports_guard.IsObject(value);
}

// typebox/build/type/types/deferred.mjs
function Deferred(action, parameters, options) {
  return exports_memory.Create({ "~kind": "Deferred" }, { type: "deferred", action, parameters, options }, {});
}
function IsDeferred(value) {
  return IsKind(value, "Deferred");
}

// typebox/build/type/engine/readonly/instantiate_add.mjs
function AddReadonlyOperation(type3) {
  return exports_memory.Update(type3, { "~readonly": true }, {});
}
function AddReadonlyAction(type3, options) {
  const result = exports_memory.Update(AddReadonlyOperation(type3), {}, options);
  return result;
}
function AddReadonlyInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return AddReadonlyAction(instantiatedType, options);
}

// typebox/build/type/engine/optional/instantiate_add.mjs
function AddOptionalOperation(type3) {
  return exports_memory.Update(type3, { "~optional": true }, {});
}
function AddOptionalAction(type3, options) {
  const result = exports_memory.Update(AddOptionalOperation(type3), {}, options);
  return result;
}
function AddOptionalInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return AddOptionalAction(instantiatedType, options);
}

// typebox/build/type/types/array.mjs
function _Array_(items3, options) {
  return exports_memory.Create({ "~kind": "Array" }, { type: "array", items: items3 }, options);
}
function IsArray3(value) {
  return IsKind(value, "Array");
}
function ArrayOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "type", "items"]);
}

// typebox/build/type/types/constructor.mjs
function Constructor(parameters, instanceType, options = {}) {
  return exports_memory.Create({ "~kind": "Constructor" }, { type: "constructor", parameters, instanceType }, options);
}
function IsConstructor3(value) {
  return IsKind(value, "Constructor");
}
function ConstructorOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "type", "parameters", "instanceType"]);
}

// typebox/build/type/types/function.mjs
function _Function_(parameters, returnType, options = {}) {
  return exports_memory.Create({ ["~kind"]: "Function" }, { type: "function", parameters, returnType }, options);
}
function IsFunction3(value) {
  return IsKind(value, "Function");
}
function FunctionOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "type", "parameters", "returnType"]);
}

// typebox/build/type/types/ref.mjs
function Ref2(ref3, options) {
  return exports_memory.Create({ ["~kind"]: "Ref" }, { $ref: ref3 }, options);
}
function IsRef2(value) {
  return IsKind(value, "Ref");
}

// typebox/build/type/types/generic.mjs
function Generic(parameters, expression) {
  return exports_memory.Create({ "~kind": "Generic" }, { type: "generic", parameters, expression });
}
function IsGeneric(value) {
  return IsKind(value, "Generic");
}

// typebox/build/type/types/any.mjs
function Any(options) {
  return exports_memory.Create({ ["~kind"]: "Any" }, {}, options);
}
function IsAny(value) {
  return IsKind(value, "Any");
}

// typebox/build/type/types/never.mjs
var NeverPattern = "(?!)";
function Never(options) {
  return exports_memory.Create({ "~kind": "Never" }, { not: {} }, options);
}
function IsNever(value) {
  return IsKind(value, "Never");
}

// typebox/build/type/action/_add_optional.mjs
function AddOptional(type3, options = {}) {
  return AddOptionalAction(type3, options);
}

// typebox/build/type/types/_optional.mjs
function IsOptional(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "~optional");
}

// typebox/build/type/types/properties.mjs
function RequiredArray(properties3) {
  return exports_guard.Keys(properties3).filter((key) => !IsOptional(properties3[key]));
}
function PropertyKeys(properties3) {
  return exports_guard.Keys(properties3);
}
function PropertyValues(properties3) {
  return exports_guard.Values(properties3);
}

// typebox/build/type/types/object.mjs
function _Object_(properties3, options = {}) {
  const requiredKeys = RequiredArray(properties3);
  const required3 = requiredKeys.length > 0 ? { required: requiredKeys } : {};
  return exports_memory.Create({ "~kind": "Object" }, { type: "object", ...required3, properties: properties3 }, options);
}
function IsObject3(value) {
  return IsKind(value, "Object");
}
function ObjectOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "type", "properties", "required"]);
}

// typebox/build/type/types/unknown.mjs
function Unknown(options) {
  return exports_memory.Create({ ["~kind"]: "Unknown" }, {}, options);
}
function IsUnknown(value) {
  return IsKind(value, "Unknown");
}

// typebox/build/type/types/cyclic.mjs
function Cyclic($defs, $ref, options) {
  const defs2 = exports_guard.Keys($defs).reduce((result, key) => {
    return { ...result, [key]: exports_memory.Update($defs[key], {}, { $id: key }) };
  }, {});
  return exports_memory.Create({ ["~kind"]: "Cyclic" }, { $defs: defs2, $ref }, options);
}
function IsCyclic(value) {
  return IsKind(value, "Cyclic");
}

// typebox/build/type/types/unsafe.mjs
function IsUnsafe(value) {
  return exports_guard.IsObjectNotArray(value) && exports_guard.HasPropertyKey(value, "~unsafe") && exports_guard.IsNull(value["~unsafe"]);
}

// typebox/build/type/types/infer.mjs
function IsInfer(value) {
  return IsKind(value, "Infer");
}

// typebox/build/type/types/dependent.mjs
function Dependent(if_, then_, else_, options = {}) {
  return exports_memory.Create({ "~kind": "Dependent" }, { if: if_, then: then_, else: else_ }, options);
}
function IsDependent(value) {
  return IsKind(value, "Dependent");
}
function DependentOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "if", "then", "else"]);
}

// typebox/build/type/types/enum.mjs
function IsEnum2(value) {
  return IsKind(value, "Enum");
}

// typebox/build/type/types/intersect.mjs
function Intersect(types2, options = {}) {
  return exports_memory.Create({ "~kind": "Intersect" }, { allOf: types2 }, options);
}
function IsIntersect(value) {
  return IsKind(value, "Intersect");
}
function IntersectOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "allOf"]);
}

// typebox/build/type/types/_codec.mjs
function IsCodec(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "~codec") && exports_guard.IsObject(value["~codec"]) && exports_guard.HasPropertyKey(value["~codec"], "encode") && exports_guard.HasPropertyKey(value["~codec"], "decode");
}
// typebox/build/type/types/_immutable.mjs
function IsImmutable(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "~immutable");
}
// typebox/build/type/action/_add_readonly.mjs
function AddReadonly(type3, options = {}) {
  return AddReadonlyAction(type3, options);
}

// typebox/build/type/types/_readonly.mjs
function IsReadonly(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "~readonly");
}
// typebox/build/type/types/_refine.mjs
function IsRefinement(value) {
  return exports_guard.IsObjectNotArray(value) && exports_guard.HasPropertyKey(value, "check") && exports_guard.HasPropertyKey(value, "error") && exports_guard.IsFunction(value.check) && exports_guard.IsFunction(value.error);
}
function IsRefine2(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "~refine") && exports_guard.IsArray(value["~refine"]) && exports_guard.Every(value["~refine"], 0, (value2) => IsRefinement(value2));
}
// typebox/build/type/types/bigint.mjs
var BigIntPattern = "-?(?:0|[1-9][0-9]*)n";
function BigInt2(options) {
  return exports_memory.Create({ "~kind": "BigInt" }, { type: "bigint" }, options);
}
function IsBigInt3(value) {
  return IsKind(value, "BigInt");
}
// typebox/build/type/types/boolean.mjs
function IsBoolean4(value) {
  return IsKind(value, "Boolean");
}
// typebox/build/type/types/integer.mjs
var IntegerPattern = "-?(?:0|[1-9][0-9]*)";
function Integer(options) {
  return exports_memory.Create({ "~kind": "Integer" }, { type: "integer" }, options);
}
function IsInteger3(value) {
  return IsKind(value, "Integer");
}
// typebox/build/type/types/literal.mjs
class InvalidLiteralValue extends Error {
  constructor(value) {
    super(`Invalid Literal value`);
    Object.defineProperty(this, "cause", {
      value: { value },
      writable: false,
      configurable: false,
      enumerable: false
    });
  }
}
function LiteralTypeName(value) {
  return exports_guard.IsBigInt(value) ? "bigint" : exports_guard.IsBoolean(value) ? "boolean" : exports_guard.IsNumber(value) ? "number" : exports_guard.IsString(value) ? "string" : (() => {
    throw new InvalidLiteralValue(value);
  })();
}
function Literal(value, options) {
  return exports_memory.Create({ "~kind": "Literal" }, { type: LiteralTypeName(value), const: value }, options);
}
function IsLiteralValue(value) {
  return exports_guard.IsBigInt(value) || exports_guard.IsBoolean(value) || exports_guard.IsNumber(value) || exports_guard.IsString(value);
}
function IsLiteralBigInt(value) {
  return IsLiteral(value) && exports_guard.IsBigInt(value.const);
}
function IsLiteralBoolean(value) {
  return IsLiteral(value) && exports_guard.IsBoolean(value.const);
}
function IsLiteralNumber(value) {
  return IsLiteral(value) && exports_guard.IsNumber(value.const);
}
function IsLiteralString(value) {
  return IsLiteral(value) && exports_guard.IsString(value.const);
}
function IsLiteral(value) {
  return IsKind(value, "Literal");
}
// typebox/build/type/types/null.mjs
function Null(options) {
  return exports_memory.Create({ "~kind": "Null" }, { type: "null" }, options);
}
function IsNull3(value) {
  return IsKind(value, "Null");
}
// typebox/build/type/types/number.mjs
var NumberPattern = "-?(?:0|[1-9][0-9]*)(?:\\.[0-9]+)?";
function Number2(options) {
  return exports_memory.Create({ "~kind": "Number" }, { type: "number" }, options);
}
function IsNumber4(value) {
  return IsKind(value, "Number");
}
// typebox/build/type/types/symbol.mjs
function Symbol2(options) {
  return exports_memory.Create({ "~kind": "Symbol" }, { type: "symbol" }, options);
}
function IsSymbol3(value) {
  return IsKind(value, "Symbol");
}
// typebox/build/type/types/string.mjs
var StringPattern = ".*";
function String2(options) {
  return exports_memory.Create({ "~kind": "String" }, { type: "string" }, options);
}
function IsString4(value) {
  return IsKind(value, "String");
}

// typebox/build/type/types/union.mjs
function Union(anyOf3, options = {}) {
  return exports_memory.Create({ "~kind": "Union" }, { anyOf: anyOf3 }, options);
}
function IsUnion(value) {
  return IsKind(value, "Union");
}
function UnionOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "anyOf"]);
}

// typebox/build/type/engine/patterns/pattern.mjs
function ParsePatternIntoTypes(pattern3) {
  const parsed = Pattern(pattern3);
  const result = exports_guard.IsEqual(parsed.length, 2) ? parsed[0] : [];
  return result;
}

// typebox/build/type/engine/template_literal/is_finite.mjs
function FromLiteral(_value) {
  return true;
}
function FromTypesReduce(types2) {
  return exports_guard.ShiftLeft(types2, (left, right) => FromType(left) ? FromTypesReduce(right) : false, () => true);
}
function FromTypes(types2) {
  const result = exports_guard.IsEqual(types2.length, 0) ? false : FromTypesReduce(types2);
  return result;
}
function FromType(type3) {
  return IsUnion(type3) ? FromTypes(type3.anyOf) : IsLiteral(type3) ? FromLiteral(type3.const) : false;
}
function IsTemplateLiteralFinite(types2) {
  const result = FromTypes(types2);
  return result;
}

// typebox/build/type/engine/template_literal/create.mjs
function TemplateLiteralCreate(pattern3) {
  return exports_memory.Create({ ["~kind"]: "TemplateLiteral" }, { type: "string", pattern: pattern3 }, {});
}

// typebox/build/type/engine/template_literal/decode.mjs
function FromLiteralPush(variants, value, result = []) {
  return exports_guard.ShiftLeft(variants, (left, right) => FromLiteralPush(right, value, [...result, `${left}${value}`]), () => result);
}
function FromLiteral2(variants, value) {
  return exports_guard.IsEqual(variants.length, 0) ? [`${value}`] : FromLiteralPush(variants, value);
}
function FromUnion(variants, types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => FromUnion(variants, right, [...result, ...FromType2(variants, left)]), () => result);
}
function FromType2(variants, type3) {
  const result = IsUnion(type3) ? FromUnion(variants, type3.anyOf) : IsLiteral(type3) ? FromLiteral2(variants, type3.const) : Unreachable();
  return result;
}
function DecodeFromSpan(variants, types2) {
  return exports_guard.ShiftLeft(types2, (left, right) => DecodeFromSpan(FromType2(variants, left), right), () => variants);
}
function VariantsToLiterals(variants) {
  return variants.map((variant) => Literal(variant));
}
function DecodeTypesAsUnion(types2) {
  const variants = DecodeFromSpan([], types2);
  const literals = VariantsToLiterals(variants);
  const result = Union(literals);
  return result;
}
function DecodeTypes(types2) {
  return exports_guard.IsEqual(types2.length, 0) ? Unreachable() : exports_guard.IsEqual(types2.length, 1) && IsLiteral(types2[0]) ? types2[0] : DecodeTypesAsUnion(types2);
}
function TemplateLiteralDecodeUnsafe(pattern3) {
  const types2 = ParsePatternIntoTypes(pattern3);
  const result = exports_guard.IsEqual(types2.length, 0) ? String2() : IsTemplateLiteralFinite(types2) ? DecodeTypes(types2) : TemplateLiteralCreate(pattern3);
  return result;
}
function TemplateLiteralDecode(pattern3) {
  const decoded = TemplateLiteralDecodeUnsafe(pattern3);
  const result = IsTemplateLiteral(decoded) ? String2() : decoded;
  return result;
}

// typebox/build/type/engine/record/record_create.mjs
function CreateRecord(key, value) {
  const type3 = "object";
  const patternProperties3 = { [key]: value };
  return exports_memory.Create({ ["~kind"]: "Record" }, { type: type3, patternProperties: patternProperties3 });
}

// typebox/build/type/engine/record/from_key_any.mjs
function FromAnyKey(value) {
  return CreateRecord(StringKey, value);
}

// typebox/build/type/engine/record/from_key_boolean.mjs
function FromBooleanKey(value) {
  return _Object_({ true: value, false: value });
}

// typebox/build/type/types/tuple.mjs
function Tuple(types2, options = {}) {
  const [items3, minItems3, additionalItems3] = [types2, types2.length, false];
  return exports_memory.Create({ ["~kind"]: "Tuple" }, { type: "array", additionalItems: additionalItems3, items: items3, minItems: minItems3 }, options);
}
function IsTuple(value) {
  return IsKind(value, "Tuple");
}
function TupleOptions(type3) {
  return exports_memory.Discard(type3, ["~kind", "type", "items", "minItems", "additionalItems"]);
}

// typebox/build/type/engine/readonly/instantiate_remove.mjs
function RemoveReadonlyOperation(type3) {
  return exports_memory.Discard(type3, ["~readonly"]);
}
function RemoveReadonlyAction(type3, options) {
  const result = exports_memory.Update(RemoveReadonlyOperation(type3), {}, options);
  return result;
}
function RemoveReadonlyInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return RemoveReadonlyAction(instantiatedType, options);
}

// typebox/build/type/action/_remove_readonly.mjs
function RemoveReadonly(type3, options = {}) {
  return RemoveReadonlyAction(type3, options);
}

// typebox/build/type/engine/optional/instantiate_remove.mjs
function RemoveOptionalOperation(type3) {
  return exports_memory.Discard(type3, ["~optional"]);
}
function RemoveOptionalAction(type3, options) {
  const result = exports_memory.Update(RemoveOptionalOperation(type3), {}, options);
  return result;
}
function RemoveOptionalInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return RemoveOptionalAction(instantiatedType, options);
}

// typebox/build/type/action/_remove_optional.mjs
function RemoveOptional(type3, options = {}) {
  return RemoveOptionalAction(type3, options);
}

// typebox/build/type/engine/tuple/to_object.mjs
function TupleElementsToProperties(types2) {
  const result = types2.reduceRight((result2, right, index3) => {
    return { [index3]: right, ...result2 };
  }, {});
  return result;
}
function TupleToObject(type3) {
  const properties3 = TupleElementsToProperties(type3.items);
  const result = _Object_(properties3);
  return result;
}

// typebox/build/type/engine/evaluate/composite.mjs
function CanComposite(type3) {
  return IsObject3(type3) || IsTuple(type3);
}
function IsReadonlyProperty(left, right) {
  return IsReadonly(left) ? IsReadonly(right) ? true : false : false;
}
function IsOptionalProperty(left, right) {
  return IsOptional(left) ? IsOptional(right) ? true : false : false;
}
function CompositeProperty(left, right) {
  const isReadonly = IsReadonlyProperty(left, right);
  const isOptional = IsOptionalProperty(left, right);
  const evaluated = EvaluateIntersect([left, right]);
  const property = RemoveReadonly(RemoveOptional(evaluated));
  return isReadonly && isOptional ? AddReadonly(AddOptional(property)) : isReadonly && !isOptional ? AddReadonly(property) : !isReadonly && isOptional ? AddOptional(property) : property;
}
function CompositePropertyKey(left, right, key) {
  return key in left ? key in right ? CompositeProperty(left[key], right[key]) : left[key] : (key in right) ? right[key] : Never();
}
function CompositeProperties(left, right) {
  const keys = new Set([...exports_guard.Keys(left), ...exports_guard.Keys(right)]);
  const result = [...keys].reduce((result2, key) => {
    return { ...result2, [key]: CompositePropertyKey(left, right, key) };
  }, {});
  return result;
}
function GetProperties(type3) {
  const result = IsObject3(type3) ? type3.properties : IsTuple(type3) ? TupleElementsToProperties(type3.items) : {};
  return result;
}
function Composite(left, right) {
  const leftProperties = GetProperties(left);
  const rightProperties = GetProperties(right);
  const properties3 = CompositeProperties(leftProperties, rightProperties);
  const result = _Object_(properties3);
  return result;
}

// typebox/build/type/engine/evaluate/narrow.mjs
function NarrowCompareRule(left, right) {
  const result = Compare(left, right);
  return exports_guard.IsEqual(result, CompareResultLeftInside) ? left : exports_guard.IsEqual(result, CompareResultRightInside) ? right : exports_guard.IsEqual(result, CompareResultEqual) ? right : Never();
}
function NarrowCompositeRule(left, right) {
  const canCompositeLeft = CanComposite(left);
  const canCompositeRight = CanComposite(right);
  return canCompositeLeft && canCompositeRight ? Composite(left, right) : canCompositeLeft && !canCompositeRight ? left : !canCompositeLeft && canCompositeRight ? right : NarrowCompareRule(left, right);
}
function Narrow(left, right) {
  return IsNever(left) ? left : IsAny(left) ? left : IsUnknown(left) ? right : IsNever(right) ? right : IsAny(right) ? right : IsUnknown(right) ? left : NarrowCompositeRule(left, right);
}

// typebox/build/type/engine/evaluate/distribute.mjs
function ShouldEvaluate(left, right) {
  const result = IsUnion(left) || IsUnion(right);
  return result;
}
function DistributeOperation(left, right) {
  const evaluatedLeft = EvaluateType(left);
  const evaluatedRight = EvaluateType(right);
  const shouldEvaluate = ShouldEvaluate(evaluatedLeft, evaluatedRight);
  const result = shouldEvaluate ? EvaluateIntersect([evaluatedLeft, evaluatedRight]) : Narrow(evaluatedLeft, evaluatedRight);
  return result;
}
function DistributeType(type3, types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => DistributeType(type3, right, [...result, DistributeOperation(left, type3)]), () => exports_guard.IsEqual(result.length, 0) ? [type3] : result);
}
function DistributeUnion(types2, distribution, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => DistributeUnion(right, distribution, [...result, ...Distribute([left], distribution)]), () => result);
}
function Distribute(types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => IsUnion(left) ? Distribute(right, DistributeUnion(left.anyOf, result)) : Distribute(right, DistributeType(left, result)), () => result);
}

// typebox/build/type/engine/exclude/operation.mjs
function ExcludeType(left, right) {
  const check3 = Extends({}, left, right);
  const result = exports_result.IsExtendsTrueLike(check3) ? [] : [left];
  return result;
}
function ExcludeUnion(left, right, result = []) {
  return exports_guard.ShiftLeft(left, (head, tail) => ExcludeUnion(tail, right, [...result, ...ExcludeType(head, right)]), () => result);
}
function ExcludeOperation(left, right) {
  const evaluated = EvaluateType(left);
  const canonical = IsUnion(evaluated) ? evaluated.anyOf : [evaluated];
  const remaining = ExcludeUnion(canonical, right);
  const result = EvaluateUnion(remaining);
  return result;
}

// typebox/build/type/engine/evaluate/evaluate.mjs
function EvaluateDependent(if_, then_, else_) {
  const intersected = EvaluateIntersect([if_, then_]);
  const excluded = ExcludeOperation(else_, if_);
  const result = EvaluateUnion([intersected, excluded]);
  return result;
}
function EvaluateEnum(values, result = []) {
  return exports_guard.ShiftLeft(values, (left, right) => EvaluateEnum(right, [...result, Literal(left)]), () => EvaluateUnion(result));
}
function EvaluateIntersect(types2) {
  const distribution = Distribute(types2);
  const broadend = Broaden(distribution);
  const result = EvaluateUnion(broadend);
  return result;
}
function EvaluateTemplateLiteral(pattern3) {
  const evaluated = TemplateLiteralDecode(pattern3);
  const result = EvaluateType(evaluated);
  return result;
}
function EvaluateUnion(types2) {
  const broadend = Broaden(types2);
  const result = EvaluateUnionFast(broadend);
  return result;
}
function EvaluateType(type3) {
  const result = IsDependent(type3) ? EvaluateDependent(type3.if, type3.then, type3.else) : IsEnum2(type3) ? EvaluateEnum(type3.enum) : IsIntersect(type3) ? EvaluateIntersect(type3.allOf) : IsTemplateLiteral(type3) ? EvaluateTemplateLiteral(type3.pattern) : IsUnion(type3) ? EvaluateUnion(type3.anyOf) : type3;
  return result;
}
function EvaluateUnionFast(types2) {
  const result = exports_guard.IsEqual(types2.length, 1) ? types2[0] : exports_guard.IsEqual(types2.length, 0) ? Never() : Union(types2);
  return result;
}

// typebox/build/type/engine/record/from_key_enum.mjs
function FromEnumKey(values, value) {
  const unionKey = EvaluateEnum(values);
  const result = FromKey(unionKey, value);
  return result;
}

// typebox/build/type/engine/record/from_key_integer.mjs
function FromIntegerKey(_key, value) {
  const result = CreateRecord(IntegerKey, value);
  return result;
}

// typebox/build/type/engine/record/from_key_intersect.mjs
function FromIntersectKey(types2, value) {
  const evaluatedKey = EvaluateIntersect(types2);
  const result = FromKey(evaluatedKey, value);
  return result;
}

// typebox/build/type/engine/record/from_key_literal.mjs
function FromLiteralKey(key, value) {
  return exports_guard.IsString(key) || exports_guard.IsNumber(key) ? _Object_({ [key]: value }) : exports_guard.IsEqual(key, false) ? _Object_({ false: value }) : exports_guard.IsEqual(key, true) ? _Object_({ true: value }) : _Object_({});
}

// typebox/build/type/engine/record/from_key_number.mjs
function FromNumberKey(_key, value) {
  const result = CreateRecord(NumberKey, value);
  return result;
}

// typebox/build/type/engine/record/from_key_string.mjs
function FromStringKey(key, value) {
  return exports_guard.HasPropertyKey(key, "pattern") && (exports_guard.IsString(key.pattern) || key.pattern instanceof RegExp) ? CreateRecord(key.pattern.toString(), value) : CreateRecord(StringKey, value);
}

// typebox/build/type/engine/record/from_key_template_literal.mjs
function FromTemplateKey(pattern3, value) {
  const types2 = ParsePatternIntoTypes(pattern3);
  const finite = IsTemplateLiteralFinite(types2);
  const result = finite ? FromKey(EvaluateTemplateLiteral(pattern3), value) : CreateRecord(pattern3, value);
  return result;
}

// typebox/build/type/engine/evaluate/flatten.mjs
function FlattenType(type3) {
  const result = IsUnion(type3) ? Flatten(type3.anyOf) : [type3];
  return result;
}
function Flatten(types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => Flatten(right, [...result, ...FlattenType(left)]), () => result);
}

// typebox/build/type/engine/record/from_key_union.mjs
function StringOrNumberCheck(types2) {
  return types2.some((type3) => IsString4(type3) || IsNumber4(type3) || IsInteger3(type3));
}
function TryBuildRecord(types2, value) {
  return exports_guard.IsEqual(StringOrNumberCheck(types2), true) ? CreateRecord(StringKey, value) : undefined;
}
function CreateProperties(types2, value) {
  return types2.reduce((result, left) => {
    return IsLiteral(left) && (exports_guard.IsString(left.const) || exports_guard.IsNumber(left.const)) ? { ...result, [left.const]: value } : result;
  }, {});
}
function CreateObject(types2, value) {
  const properties3 = CreateProperties(types2, value);
  const result = _Object_(properties3);
  return result;
}
function FromUnionKey(types2, value) {
  const flattened = Flatten(types2);
  const record = TryBuildRecord(flattened, value);
  return IsSchema2(record) ? record : CreateObject(flattened, value);
}

// typebox/build/type/engine/record/from_key.mjs
function FromKey(key, value) {
  const result = IsAny(key) ? FromAnyKey(value) : IsBoolean4(key) ? FromBooleanKey(value) : IsEnum2(key) ? FromEnumKey(key.enum, value) : IsInteger3(key) ? FromIntegerKey(key, value) : IsIntersect(key) ? FromIntersectKey(key.allOf, value) : IsLiteral(key) ? FromLiteralKey(key.const, value) : IsNumber4(key) ? FromNumberKey(key, value) : IsUnion(key) ? FromUnionKey(key.anyOf, value) : IsString4(key) ? FromStringKey(key, value) : IsTemplateLiteral(key) ? FromTemplateKey(key.pattern, value) : _Object_({});
  return result;
}

// typebox/build/type/engine/record/instantiate.mjs
function RecordAction(key, value, options) {
  const result = CanInstantiate([key]) ? exports_memory.Update(FromKey(key, value), {}, options) : RecordDeferred(key, value, options);
  return result;
}
function RecordInstantiate(context, state2, key, value, options) {
  const instantiatedKey = InstantiateType(context, state2, key);
  const instantiatedValue = InstantiateType(context, state2, value);
  return RecordAction(instantiatedKey, instantiatedValue, options);
}

// typebox/build/type/types/record.mjs
var IntegerKey = `^${IntegerPattern}$`;
var NumberKey = `^${NumberPattern}$`;
var StringKey = `^${StringPattern}$`;
function RecordDeferred(key, value, options = {}) {
  return Deferred("Record", [key, value], options);
}
function Record(key, value, options = {}) {
  return RecordAction(key, value, options);
}
function RecordFromPattern(pattern3, value) {
  return CreateRecord(pattern3, value);
}
function RecordPatternToType(pattern3) {
  const result = exports_guard.IsEqual(pattern3, StringKey) ? String2() : exports_guard.IsEqual(pattern3, IntegerKey) ? Integer() : exports_guard.IsEqual(pattern3, NumberKey) ? Number2() : TemplateLiteralDecodeUnsafe(pattern3);
  return result;
}
function RecordPattern(type3) {
  return exports_guard.Keys(type3.patternProperties)[0];
}
function RecordKey(type3) {
  const pattern3 = RecordPattern(type3);
  const result = RecordPatternToType(pattern3);
  return result;
}
function RecordValue(type3) {
  return type3.patternProperties[RecordPattern(type3)];
}
function IsRecord(value) {
  return IsKind(value, "Record");
}
// typebox/build/type/types/rest.mjs
function Rest(type3) {
  return exports_memory.Create({ "~kind": "Rest" }, { type: "rest", items: type3 }, {});
}
function IsRest(value) {
  return IsKind(value, "Rest");
}
// typebox/build/type/types/this.mjs
function IsThis(value) {
  return IsKind(value, "This");
}
// typebox/build/type/types/undefined.mjs
function Undefined(options) {
  return exports_memory.Create({ "~kind": "Undefined" }, { type: "undefined" }, options);
}
function IsUndefined3(value) {
  return IsKind(value, "Undefined");
}
// typebox/build/type/types/void.mjs
function IsVoid(value) {
  return IsKind(value, "Void");
}
// typebox/build/type/script/mapping.mjs
function PatternBigIntMapping(input) {
  return BigInt2();
}
function PatternStringMapping(input) {
  return String2();
}
function PatternNumberMapping(input) {
  return Number2();
}
function PatternIntegerMapping(input) {
  return Integer();
}
function PatternNeverMapping(input) {
  return Never();
}
function PatternTextMapping(input) {
  return Literal(input);
}
function PatternBaseMapping(input) {
  return input;
}
function PatternGroupMapping(input) {
  return Union(input[1]);
}
function PatternUnionMapping(input) {
  return input.length === 3 ? [...input[0], ...input[2]] : input.length === 1 ? [...input[0]] : [];
}
function PatternTermMapping(input) {
  return [input[0], ...input[1]];
}
function PatternBodyMapping(input) {
  return input;
}
function PatternMapping(input) {
  return input[1];
}
// typebox/build/type/script/token/internal/match.mjs
function IsMatch(value) {
  return IsEqual(value.length, 2);
}
function Match3(input, ok, fail) {
  return IsMatch(input) ? ok(input[0], input[1]) : fail();
}

// typebox/build/type/script/token/internal/take.mjs
function TakeVariant(variant, input) {
  return IsEqual(input.indexOf(variant), 0) ? [variant, input.slice(variant.length)] : [];
}
function Take(variants, input) {
  for (let i = 0;i < variants.length; i++) {
    const result = TakeVariant(variants[i], input);
    if (IsMatch(result))
      return result;
  }
  return [];
}

// typebox/build/type/script/token/internal/char.mjs
function Range(start, end) {
  return Array.from({ length: end - start + 1 }, (_, i) => String.fromCharCode(start + i));
}
var Alpha = [
  ...Range(97, 122),
  ...Range(65, 90)
];
var Zero = "0";
var NonZero = Range(49, 57);
var Digit = [Zero, ...NonZero];
var WhiteSpace = " ";
var NewLine = `
`;
var UnderScore = "_";
var DollarSign = "$";

// typebox/build/type/script/token/internal/trim.mjs
var LineComment = "//";
var OpenComment = "/*";
var CloseComment = "*/";
function DiscardMultilineComment(input) {
  const index3 = input.indexOf(CloseComment);
  const result = IsEqual(index3, -1) ? "" : input.slice(index3 + 2);
  return result;
}
function DiscardLineComment(input) {
  const index3 = input.indexOf(NewLine);
  const result = IsEqual(index3, -1) ? "" : input.slice(index3);
  return result;
}
function TrimStartUntilNewline(input) {
  return input.replace(/^[ \t\r\f\v]+/, "");
}
function TrimWhitespace(input) {
  const trimmed = TrimStartUntilNewline(input);
  return trimmed.startsWith(OpenComment) ? TrimWhitespace(DiscardMultilineComment(trimmed.slice(2))) : trimmed.startsWith(LineComment) ? TrimWhitespace(DiscardLineComment(trimmed.slice(2))) : trimmed;
}
function Trim(input) {
  const trimmed = input.trimStart();
  return trimmed.startsWith(OpenComment) ? Trim(DiscardMultilineComment(trimmed.slice(2))) : trimmed.startsWith(LineComment) ? Trim(DiscardLineComment(trimmed.slice(2))) : trimmed;
}

// typebox/build/type/script/token/unsigned_integer.mjs
var AllowedDigits = [...Digit, UnderScore];
// typebox/build/type/script/token/const.mjs
function TakeConst(const_, input) {
  return Take([const_], input);
}
function Const(const_, input) {
  return IsEqual(const_, "") ? ["", input] : const_.startsWith(NewLine) ? TakeConst(const_, TrimWhitespace(input)) : const_.startsWith(WhiteSpace) ? TakeConst(const_, input) : TakeConst(const_, Trim(input));
}
// typebox/build/type/script/token/ident.mjs
var Initial = [...Alpha, UnderScore, DollarSign];
var Remaining = [...Initial, ...Digit];
// typebox/build/type/script/token/unsigned_number.mjs
var AllowedDigits2 = [...Digit, UnderScore];
// typebox/build/type/script/token/until.mjs
function TakeOne(input) {
  const result = IsEqual(input, "") ? [] : [input.slice(0, 1), input.slice(1)];
  return result;
}
function IsInputMatchSentinal(end, input) {
  return ShiftLeft(end, (left, right) => input.startsWith(left) ? true : IsInputMatchSentinal(right, input), () => false);
}
function Until(end, input, result = "") {
  return Match3(TakeOne(input), (One, Rest2) => IsInputMatchSentinal(end, input) ? [result, input] : Until(end, Rest2, `${result}${One}`), () => []);
}
// typebox/build/type/script/token/until_1.mjs
function Until_1(end, input) {
  return Match3(Until(end, input), (Until2, UntilRest) => IsEqual(Until2, "") ? [] : [Until2, UntilRest], () => []);
}
// typebox/build/type/script/parser.mjs
var If2 = (result, left, right = () => []) => result.length === 2 ? left(result) : right();
var PatternBigInt = (input) => If2(Const("-?(?:0|[1-9][0-9]*)n", input), ([_0, input2]) => [PatternBigIntMapping(_0), input2]);
var PatternString = (input) => If2(Const(".*", input), ([_0, input2]) => [PatternStringMapping(_0), input2]);
var PatternNumber = (input) => If2(Const("-?(?:0|[1-9][0-9]*)(?:\\.[0-9]+)?", input), ([_0, input2]) => [PatternNumberMapping(_0), input2]);
var PatternInteger = (input) => If2(Const("-?(?:0|[1-9][0-9]*)", input), ([_0, input2]) => [PatternIntegerMapping(_0), input2]);
var PatternNever = (input) => If2(Const("(?!)", input), ([_0, input2]) => [PatternNeverMapping(_0), input2]);
var PatternText = (input) => If2(Until_1(["-?(?:0|[1-9][0-9]*)n", ".*", "-?(?:0|[1-9][0-9]*)(?:\\.[0-9]+)?", "-?(?:0|[1-9][0-9]*)", "(?!)", "(", ")", "$", "|"], input), ([_0, input2]) => [PatternTextMapping(_0), input2]);
var PatternBase = (input) => If2(If2(PatternBigInt(input), ([_0, input2]) => [_0, input2], () => If2(PatternString(input), ([_0, input2]) => [_0, input2], () => If2(PatternNumber(input), ([_0, input2]) => [_0, input2], () => If2(PatternInteger(input), ([_0, input2]) => [_0, input2], () => If2(PatternNever(input), ([_0, input2]) => [_0, input2], () => If2(PatternGroup(input), ([_0, input2]) => [_0, input2], () => If2(PatternText(input), ([_0, input2]) => [_0, input2], () => []))))))), ([_0, input2]) => [PatternBaseMapping(_0), input2]);
var PatternGroup = (input) => If2(If2(Const("(", input), ([_0, input2]) => If2(PatternBody(input2), ([_1, input3]) => If2(Const(")", input3), ([_2, input4]) => [[_0, _1, _2], input4]))), ([_0, input2]) => [PatternGroupMapping(_0), input2]);
var PatternUnion = (input) => If2(If2(If2(PatternTerm(input), ([_0, input2]) => If2(Const("|", input2), ([_1, input3]) => If2(PatternUnion(input3), ([_2, input4]) => [[_0, _1, _2], input4]))), ([_0, input2]) => [_0, input2], () => If2(If2(PatternTerm(input), ([_0, input2]) => [[_0], input2]), ([_0, input2]) => [_0, input2], () => If2([[], input], ([_0, input2]) => [_0, input2], () => []))), ([_0, input2]) => [PatternUnionMapping(_0), input2]);
var PatternTerm = (input) => If2(If2(PatternBase(input), ([_0, input2]) => If2(PatternBody(input2), ([_1, input3]) => [[_0, _1], input3])), ([_0, input2]) => [PatternTermMapping(_0), input2]);
var PatternBody = (input) => If2(If2(PatternUnion(input), ([_0, input2]) => [_0, input2], () => If2(PatternTerm(input), ([_0, input2]) => [_0, input2], () => [])), ([_0, input2]) => [PatternBodyMapping(_0), input2]);
var Pattern = (input) => If2(If2(Const("^", input), ([_0, input2]) => If2(PatternBody(input2), ([_1, input3]) => If2(Const("$", input3), ([_2, input4]) => [[_0, _1, _2], input4]))), ([_0, input2]) => [PatternMapping(_0), input2]);

// typebox/build/type/engine/template_literal/encode.mjs
function JoinString(input) {
  return input.join("|");
}
function UnwrapTemplateLiteralPattern(pattern3) {
  return pattern3.slice(1, pattern3.length - 1);
}
function EncodeLiteral(value, right, pattern3) {
  return EncodeTypes(right, `${pattern3}${value}`);
}
function EncodeBigInt(right, pattern3) {
  return EncodeTypes(right, `${pattern3}${BigIntPattern}`);
}
function EncodeInteger(right, pattern3) {
  return EncodeTypes(right, `${pattern3}${IntegerPattern}`);
}
function EncodeNumber(right, pattern3) {
  return EncodeTypes(right, `${pattern3}${NumberPattern}`);
}
function EncodeBoolean(right, pattern3) {
  return EncodeType(Union([Literal("false"), Literal("true")]), right, pattern3);
}
function EncodeString(right, pattern3) {
  return EncodeTypes(right, `${pattern3}${StringPattern}`);
}
function EncodeTemplateLiteral(templatePattern, right, pattern3) {
  return EncodeTypes(right, `${pattern3}${UnwrapTemplateLiteralPattern(templatePattern)}`);
}
function EncodeTemplateLiteralDeferred(types2, right, pattern3) {
  const templateLiteral = TemplateLiteralAction(types2, {});
  const result = EncodeType(templateLiteral, right, pattern3);
  return result;
}
function EncodeEnum(values, right, pattern3) {
  const evaluated = EvaluateEnum(values);
  return EncodeType(evaluated, right, pattern3);
}
function EncodeUnion(types2, right, pattern3, result = []) {
  return exports_guard.ShiftLeft(types2, (head, tail) => EncodeUnion(tail, right, pattern3, [...result, EncodeType(head, [], "")]), () => EncodeTypes(right, `${pattern3}(${JoinString(result)})`));
}
function EncodeType(type3, right, pattern3) {
  return IsEnum2(type3) ? EncodeEnum(type3.enum, right, pattern3) : IsInteger3(type3) ? EncodeInteger(right, pattern3) : IsLiteral(type3) ? EncodeLiteral(type3.const, right, pattern3) : IsBigInt3(type3) ? EncodeBigInt(right, pattern3) : IsBoolean4(type3) ? EncodeBoolean(right, pattern3) : IsNumber4(type3) ? EncodeNumber(right, pattern3) : IsString4(type3) ? EncodeString(right, pattern3) : IsTemplateLiteral(type3) ? EncodeTemplateLiteral(type3.pattern, right, pattern3) : IsTemplateLiteralDeferred(type3) ? EncodeTemplateLiteralDeferred(type3.parameters[0], right, pattern3) : IsUnion(type3) ? EncodeUnion(type3.anyOf, right, pattern3) : NeverPattern;
}
function EncodeTypes(types2, pattern3) {
  return exports_guard.ShiftLeft(types2, (left, right) => EncodeType(left, right, pattern3), () => pattern3);
}
function EncodePattern(types2) {
  const encoded = EncodeTypes(types2, "");
  const result = `^${encoded}$`;
  return result;
}
function TemplateLiteralEncode(types2) {
  const pattern3 = EncodePattern(types2);
  const result = TemplateLiteralCreate(pattern3);
  return result;
}

// typebox/build/type/engine/template_literal/instantiate.mjs
function TemplateLiteralAction(types2, options) {
  const result = CanInstantiate(types2) ? exports_memory.Update(TemplateLiteralEncode(types2), {}, options) : TemplateLiteralDeferred(types2, options);
  return result;
}
function TemplateLiteralInstantiate(context, state2, types2, options) {
  const instantiatedTypes = InstantiateTypes(context, state2, types2);
  return TemplateLiteralAction(instantiatedTypes, options);
}

// typebox/build/type/types/template_literal.mjs
function TemplateLiteralDeferred(types2, options = {}) {
  return Deferred("TemplateLiteral", [types2], options);
}
function IsTemplateLiteralDeferred(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "action") && exports_guard.IsEqual(value.action, "TemplateLiteral");
}
function IsTemplateLiteral(value) {
  return IsKind(value, "TemplateLiteral");
}

// typebox/build/type/extends/result.mjs
var exports_result = {};
__export(exports_result, {
  Match: () => Match4,
  IsExtendsUnion: () => IsExtendsUnion,
  IsExtendsTrueLike: () => IsExtendsTrueLike,
  IsExtendsTrue: () => IsExtendsTrue,
  IsExtendsFalse: () => IsExtendsFalse,
  ExtendsUnion: () => ExtendsUnion,
  ExtendsTrue: () => ExtendsTrue,
  ExtendsFalse: () => ExtendsFalse
});
function ExtendsUnion(inferred) {
  return exports_memory.Create({ ["~kind"]: "ExtendsUnion" }, { inferred });
}
function IsExtendsUnion(value) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, "~kind") && exports_guard.HasPropertyKey(value, "inferred") && exports_guard.IsEqual(value["~kind"], "ExtendsUnion") && exports_guard.IsObject(value.inferred);
}
function ExtendsTrue(inferred) {
  return exports_memory.Create({ ["~kind"]: "ExtendsTrue" }, { inferred });
}
function IsExtendsTrue(value) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, "~kind") && exports_guard.HasPropertyKey(value, "inferred") && exports_guard.IsEqual(value["~kind"], "ExtendsTrue") && exports_guard.IsObject(value.inferred);
}
function ExtendsFalse() {
  return exports_memory.Create({ ["~kind"]: "ExtendsFalse" }, {});
}
function IsExtendsFalse(value) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, "~kind") && exports_guard.IsEqual(value["~kind"], "ExtendsFalse");
}
function IsExtendsTrueLike(value) {
  return IsExtendsUnion(value) || IsExtendsTrue(value);
}
function Match4(result, true_, false_) {
  return IsExtendsTrueLike(result) ? true_(result.inferred) : false_();
}

// typebox/build/type/extends/extends_right.mjs
function ExtendsRightInfer(inferred, name, left, right) {
  return Match4(ExtendsLeft(inferred, left, right), (checkInferred) => ExtendsTrue(exports_memory.Assign(exports_memory.Assign(inferred, checkInferred), { [name]: left })), () => ExtendsFalse());
}
function ExtendsRightAny(inferred, _left) {
  return ExtendsTrue(inferred);
}
function ExtendsRightDependent(inferred, left, if_, then_, else_) {
  return Match4(ExtendsLeft(inferred, left, if_), (inferred2) => Match4(ExtendsLeft(inferred2, left, then_), (inferred3) => ExtendsTrue(inferred3), () => ExtendsFalse()), () => Match4(ExtendsLeft(inferred, left, else_), (inferred2) => ExtendsTrue(inferred2), () => ExtendsFalse()));
}
function ExtendsRightEnum(inferred, left, right) {
  const evaluated = EvaluateEnum(right);
  return ExtendsLeft(inferred, left, evaluated);
}
function ExtendsRightIntersect(inferred, left, right) {
  return exports_guard.ShiftLeft(right, (head, tail) => Match4(ExtendsLeft(inferred, left, head), (inferred2) => ExtendsRightIntersect(inferred2, left, tail), () => ExtendsFalse()), () => ExtendsTrue(inferred));
}
function ExtendsRightTemplateLiteral(inferred, left, right) {
  const evaluated = EvaluateTemplateLiteral(right);
  return ExtendsLeft(inferred, left, evaluated);
}
function ExtendsRightUnion(inferred, left, right) {
  return exports_guard.ShiftLeft(right, (head, tail) => Match4(ExtendsLeft(inferred, left, head), (inferred2) => ExtendsTrue(inferred2), () => ExtendsRightUnion(inferred, left, tail)), () => ExtendsFalse());
}
function ExtendsRight(inferred, left, right) {
  return IsAny(right) ? ExtendsRightAny(inferred, left) : IsDependent(right) ? ExtendsRightDependent(inferred, left, right.if, right.then, right.else) : IsEnum2(right) ? ExtendsRightEnum(inferred, left, right.enum) : IsInfer(right) ? ExtendsRightInfer(inferred, right.name, left, right.extends) : IsIntersect(right) ? ExtendsRightIntersect(inferred, left, right.allOf) : IsTemplateLiteral(right) ? ExtendsRightTemplateLiteral(inferred, left, right.pattern) : IsUnion(right) ? ExtendsRightUnion(inferred, left, right.anyOf) : IsUnknown(right) ? ExtendsTrue(inferred) : ExtendsFalse();
}

// typebox/build/type/extends/any.mjs
function ExtendsAny(inferred, left, right) {
  return IsInfer(right) ? ExtendsRight(inferred, left, right) : IsAny(right) ? ExtendsTrue(inferred) : IsUnknown(right) ? ExtendsTrue(inferred) : ExtendsUnion(inferred);
}

// typebox/build/type/extends/array.mjs
function ExtendsImmutable(left, right) {
  const isImmutableLeft = IsImmutable(left);
  const isImmutableRight = IsImmutable(right);
  return isImmutableLeft && isImmutableRight ? true : !isImmutableLeft && isImmutableRight ? true : isImmutableLeft && !isImmutableRight ? false : true;
}
function ExtendsArray(inferred, arrayLeft, left, right) {
  return IsArray3(right) ? ExtendsImmutable(arrayLeft, right) ? ExtendsLeft(inferred, left, right.items) : ExtendsFalse() : ExtendsRight(inferred, arrayLeft, right);
}

// typebox/build/type/extends/bigint.mjs
function ExtendsBigInt(inferred, left, right) {
  return IsBigInt3(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/boolean.mjs
function ExtendsBoolean(inferred, left, right) {
  return IsBoolean4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/parameters.mjs
function ParameterCompare(inferred, left, leftRest, right, rightRest) {
  const checkLeft = IsInfer(right) ? left : right;
  const checkRight = IsInfer(right) ? right : left;
  const isLeftOptional = IsOptional(left);
  const isRightOptional = IsOptional(right);
  return !isLeftOptional && isRightOptional ? ExtendsFalse() : Match4(ExtendsLeft(inferred, checkLeft, checkRight), (inferred2) => ExtendsParameters(inferred2, leftRest, rightRest), () => ExtendsFalse());
}
function ParameterRight(inferred, left, leftRest, rightRest) {
  return exports_guard.ShiftLeft(rightRest, (head, tail) => ParameterCompare(inferred, left, leftRest, head, tail), () => IsOptional(left) ? ExtendsTrue(inferred) : ExtendsFalse());
}
function ParametersLeft(inferred, left, rightRest) {
  return exports_guard.ShiftLeft(left, (head, tail) => ParameterRight(inferred, head, tail, rightRest), () => ExtendsTrue(inferred));
}
function ExtendsParameters(inferred, left, right) {
  return ParametersLeft(inferred, left, right);
}

// typebox/build/type/extends/return_type.mjs
function ExtendsReturnType(inferred, left, right) {
  return IsVoid(right) ? ExtendsTrue(inferred) : ExtendsLeft(inferred, left, right);
}

// typebox/build/type/extends/constructor.mjs
function ExtendsConstructor(inferred, parameters, returnType, right) {
  return IsAny(right) ? ExtendsTrue(inferred) : IsUnknown(right) ? ExtendsTrue(inferred) : IsConstructor3(right) ? Match4(ExtendsParameters(inferred, parameters, right["parameters"]), (inferred2) => ExtendsReturnType(inferred2, returnType, right["instanceType"]), () => ExtendsFalse()) : ExtendsFalse();
}

// typebox/build/type/extends/dependent.mjs
function ExtendsDependent(inferred, if_, then_, else_, right) {
  return Match4(ExtendsLeft(inferred, if_, right), () => ExtendsLeft(inferred, then_, right), () => ExtendsLeft(inferred, else_, right));
}

// typebox/build/type/extends/enum.mjs
function ExtendsEnum(inferred, left, right) {
  const evaluated = EvaluateEnum(left);
  return ExtendsLeft(inferred, evaluated, right);
}

// typebox/build/type/extends/function.mjs
function ExtendsFunction(inferred, parameters, returnType, right) {
  return IsAny(right) ? ExtendsTrue(inferred) : IsUnknown(right) ? ExtendsTrue(inferred) : IsFunction3(right) ? Match4(ExtendsParameters(inferred, parameters, right["parameters"]), (inferred2) => ExtendsReturnType(inferred2, returnType, right["returnType"]), () => ExtendsFalse()) : ExtendsFalse();
}

// typebox/build/type/extends/integer.mjs
function ExtendsInteger(inferred, left, right) {
  return IsInteger3(right) ? ExtendsTrue(inferred) : IsNumber4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/intersect.mjs
function ExtendsIntersect(inferred, left, right) {
  const evaluated = EvaluateIntersect(left);
  return ExtendsLeft(inferred, evaluated, right);
}

// typebox/build/type/extends/literal.mjs
function ExtendsLiteralValue(inferred, left, right) {
  return left === right ? ExtendsTrue(inferred) : ExtendsFalse();
}
function ExtendsLiteralBigInt(inferred, left, right) {
  return IsLiteral(right) ? ExtendsLiteralValue(inferred, left, right.const) : IsBigInt3(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, Literal(left), right);
}
function ExtendsLiteralBoolean(inferred, left, right) {
  return IsLiteral(right) ? ExtendsLiteralValue(inferred, left, right.const) : IsBoolean4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, Literal(left), right);
}
function ExtendsLiteralNumber(inferred, left, right) {
  return IsLiteral(right) ? ExtendsLiteralValue(inferred, left, right.const) : IsNumber4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, Literal(left), right);
}
function ExtendsLiteralString(inferred, left, right) {
  return IsLiteral(right) ? ExtendsLiteralValue(inferred, left, right.const) : IsString4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, Literal(left), right);
}
function ExtendsLiteral(inferred, left, right) {
  return exports_guard.IsBigInt(left.const) ? ExtendsLiteralBigInt(inferred, left.const, right) : exports_guard.IsBoolean(left.const) ? ExtendsLiteralBoolean(inferred, left.const, right) : exports_guard.IsNumber(left.const) ? ExtendsLiteralNumber(inferred, left.const, right) : exports_guard.IsString(left.const) ? ExtendsLiteralString(inferred, left.const, right) : Unreachable();
}

// typebox/build/type/extends/never.mjs
function ExtendsNever(inferred, left, right) {
  return IsInfer(right) ? ExtendsRight(inferred, left, right) : ExtendsTrue(inferred);
}

// typebox/build/type/extends/null.mjs
function ExtendsNull(inferred, left, right) {
  return IsNull3(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/number.mjs
function ExtendsNumber(inferred, left, right) {
  return IsNumber4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/object.mjs
function ExtendsPropertyOptional(inferred, left, right) {
  return IsOptional(left) ? IsOptional(right) ? ExtendsTrue(inferred) : ExtendsFalse() : ExtendsTrue(inferred);
}
function ExtendsProperty(inferred, left, right) {
  return IsInfer(right) && IsNever(right.extends) ? ExtendsFalse() : Match4(ExtendsLeft(inferred, left, right), (inferred2) => ExtendsPropertyOptional(inferred2, left, right), () => ExtendsFalse());
}
function ExtractInferredProperties(keys, properties4) {
  return keys.reduce((result, key) => {
    return key in properties4 ? IsExtendsTrueLike(properties4[key]) ? { ...result, ...properties4[key].inferred } : Unreachable() : Unreachable();
  }, {});
}
function ExtendsPropertiesComparer(inferred, left, right) {
  const properties4 = {};
  for (const rightKey of exports_guard.Keys(right)) {
    properties4[rightKey] = rightKey in left ? ExtendsProperty({}, left[rightKey], right[rightKey]) : IsOptional(right[rightKey]) ? IsInfer(right[rightKey]) ? ExtendsTrue(exports_memory.Assign(inferred, { [right[rightKey].name]: right[rightKey].extends })) : ExtendsTrue(inferred) : ExtendsFalse();
  }
  const checked = exports_guard.Values(properties4).every((result) => IsExtendsTrueLike(result));
  const extracted = checked ? ExtractInferredProperties(exports_guard.Keys(properties4), properties4) : {};
  return checked ? ExtendsTrue(extracted) : ExtendsFalse();
}
function ExtendsProperties(inferred, left, right) {
  const compared = ExtendsPropertiesComparer(inferred, left, right);
  return IsExtendsTrueLike(compared) ? ExtendsTrue(exports_memory.Assign(inferred, compared.inferred)) : ExtendsFalse();
}
function ExtendsObjectToObject(inferred, left, right) {
  return ExtendsProperties(inferred, left, right);
}
function RecordMergeInferred(left, right) {
  return exports_guard.Keys(right).reduce((result, key) => {
    return {
      ...result,
      [key]: exports_guard.HasPropertyKey(left, key) ? IsUnion(result[key]) ? Union([...result[key].anyOf, right[key]]) : Union([left[key], right[key]]) : right[key]
    };
  }, left);
}
function ExtendsRecordComparer(properties4, keys, type3, result) {
  return exports_guard.ShiftLeft(keys, (left, right) => Match4(ExtendsLeft({}, properties4[left], type3), (inferred) => ExtendsRecordComparer(properties4, right, type3, RecordMergeInferred(result, inferred)), () => ExtendsFalse()), () => ExtendsTrue(result));
}
function ExtendsObjectToRecord(inferred, properties4, _pattern, value) {
  const keys = exports_guard.Keys(properties4);
  const result = ExtendsRecordComparer(properties4, keys, value, inferred);
  return result;
}
function ExtendsObject(inferred, left, right) {
  return IsRecord(right) ? ExtendsObjectToRecord(inferred, left, RecordPattern(right), RecordValue(right)) : IsObject3(right) ? ExtendsObjectToObject(inferred, left, right.properties) : ExtendsRight(inferred, _Object_(left), right);
}

// typebox/build/type/extends/record.mjs
function FromObject4(inferred, properties4) {
  return exports_guard.IsEqual(exports_guard.Keys(properties4).length, 0) ? ExtendsTrue(inferred) : ExtendsFalse();
}
function FromRecord(inferred, _leftKey, leftValue, _rightKey, rightValue) {
  return ExtendsLeft(inferred, leftValue, rightValue);
}
function ExtendsRecord(inferred, leftPattern, leftValue, right) {
  return IsRecord(right) ? FromRecord(inferred, RecordPatternToType(leftPattern), leftValue, RecordPatternToType(RecordPattern(right)), RecordValue(right)) : IsObject3(right) ? FromObject4(inferred, right.properties) : IsAny(right) ? ExtendsTrue(inferred) : IsUnknown(right) ? ExtendsTrue(inferred) : ExtendsFalse();
}

// typebox/build/type/extends/string.mjs
function ExtendsString(inferred, left, right) {
  return IsString4(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/symbol.mjs
function ExtendsSymbol(inferred, left, right) {
  return IsSymbol3(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/template_literal.mjs
function ExtendsTemplateLiteral(inferred, left, right) {
  const evaluated = EvaluateTemplateLiteral(left);
  return ExtendsLeft(inferred, evaluated, right);
}

// typebox/build/type/extends/inference.mjs
function Inferrable(name, type3) {
  return exports_memory.Create({ "~kind": "Inferrable" }, { name, type: type3 }, {});
}
function IsInferable(value) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, "~kind") && exports_guard.HasPropertyKey(value, "name") && exports_guard.HasPropertyKey(value, "type") && exports_guard.IsEqual(value["~kind"], "Inferrable") && exports_guard.IsString(value.name) && exports_guard.IsObject(value.type);
}
function TryRestInferable(type3) {
  return IsRest(type3) ? IsInfer(type3.items) ? IsArray3(type3.items.extends) ? Inferrable(type3.items.name, type3.items.extends.items) : IsUnknown(type3.items.extends) ? Inferrable(type3.items.name, type3.items.extends) : undefined : Unreachable() : undefined;
}
function TryInferable(type3) {
  return IsInfer(type3) ? Inferrable(type3.name, type3.extends) : undefined;
}
function TryInferResults(rest3, right, result = []) {
  return exports_guard.ShiftLeft(rest3, (head, tail) => Match4(ExtendsLeft({}, head, right), () => TryInferResults(tail, right, [...result, head]), () => {
    return;
  }), () => result);
}
function InferTupleResult(inferred, name, left, right) {
  const results = TryInferResults(left, right);
  return exports_guard.IsArray(results) ? ExtendsTrue(exports_memory.Assign(inferred, { [name]: Tuple(results) })) : ExtendsFalse();
}
function InferUnionResult(inferred, name, left, right) {
  const results = TryInferResults(left, right);
  return exports_guard.IsArray(results) ? ExtendsTrue(exports_memory.Assign(inferred, { [name]: Union(results) })) : ExtendsFalse();
}

// typebox/build/type/extends/tuple.mjs
function Reverse(types2) {
  return [...types2].reverse();
}
function ApplyReverse(types2, reversed) {
  return reversed ? Reverse(types2) : types2;
}
function Reversed(types2) {
  const first = types2.length > 0 ? types2[0] : undefined;
  const inferrable = IsSchema2(first) ? TryRestInferable(first) : undefined;
  return IsSchema2(inferrable);
}
function ElementsCompare(inferred, reversed, left, leftRest, right, rightRest) {
  return Match4(ExtendsLeft(inferred, left, right), (checkInferred) => Elements(checkInferred, reversed, leftRest, rightRest), () => ExtendsFalse());
}
function ElementsLeft(inferred, reversed, leftRest, right, rightRest) {
  const inferable = TryRestInferable(right);
  return IsInferable(inferable) ? InferTupleResult(inferred, inferable["name"], ApplyReverse(leftRest, reversed), inferable["type"]) : exports_guard.ShiftLeft(leftRest, (head, tail) => ElementsCompare(inferred, reversed, head, tail, right, rightRest), () => ExtendsFalse());
}
function ElementsRight(inferred, reversed, leftRest, rightRest) {
  return exports_guard.ShiftLeft(rightRest, (head, tail) => ElementsLeft(inferred, reversed, leftRest, head, tail), () => exports_guard.IsEqual(leftRest.length, 0) ? ExtendsTrue(inferred) : ExtendsFalse());
}
function Elements(inferred, reversed, leftRest, rightRest) {
  return ElementsRight(inferred, reversed, leftRest, rightRest);
}
function ExtendsTupleToTuple(inferred, left, right) {
  const instantiatedRight = InstantiateElements(inferred, State([], []), right);
  const reversed = Reversed(instantiatedRight);
  return Elements(inferred, reversed, ApplyReverse(left, reversed), ApplyReverse(instantiatedRight, reversed));
}
function ExtendsTupleToArray(inferred, left, right) {
  const inferrable = TryInferable(right);
  return IsInferable(inferrable) ? InferUnionResult(inferred, inferrable["name"], left, inferrable["type"]) : exports_guard.ShiftLeft(left, (head, tail) => Match4(ExtendsLeft(inferred, head, right), (inferred2) => ExtendsTupleToArray(inferred2, tail, right), () => ExtendsFalse()), () => ExtendsTrue(inferred));
}
function ExtendsTuple(inferred, left, right) {
  const instantiatedLeft = InstantiateElements(inferred, State([], []), left);
  return IsTuple(right) ? ExtendsTupleToTuple(inferred, instantiatedLeft, right.items) : IsArray3(right) ? ExtendsTupleToArray(inferred, instantiatedLeft, right.items) : ExtendsRight(inferred, Tuple(instantiatedLeft), right);
}

// typebox/build/type/extends/undefined.mjs
function ExtendsUndefined(inferred, left, right) {
  return IsVoid(right) ? ExtendsTrue(inferred) : IsUndefined3(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/union.mjs
function ExtendsUnionSome(inferred, type3, unionTypes) {
  return exports_guard.ShiftLeft(unionTypes, (head, tail) => Match4(ExtendsLeft(inferred, type3, head), (inferred2) => ExtendsTrue(inferred2), () => ExtendsUnionSome(inferred, type3, tail)), () => ExtendsFalse());
}
function ExtendsUnionLeft(inferred, left, right) {
  return exports_guard.ShiftLeft(left, (head, tail) => Match4(ExtendsUnionSome(inferred, head, right), (inferred2) => ExtendsUnionLeft(inferred2, tail, right), () => ExtendsFalse()), () => ExtendsTrue(inferred));
}
function ExtendsUnion2(inferred, left, right) {
  const inferrable = TryInferable(right);
  return IsInferable(inferrable) ? InferUnionResult(inferred, inferrable.name, left, inferrable.type) : IsUnion(right) ? ExtendsUnionLeft(inferred, left, right.anyOf) : ExtendsUnionLeft(inferred, left, [right]);
}

// typebox/build/type/extends/unknown.mjs
function ExtendsUnknown(inferred, left, right) {
  return IsInfer(right) ? ExtendsRight(inferred, left, right) : IsAny(right) ? ExtendsTrue(inferred) : IsUnknown(right) ? ExtendsTrue(inferred) : ExtendsFalse();
}

// typebox/build/type/extends/void.mjs
function ExtendsVoid(inferred, left, right) {
  return IsVoid(right) ? ExtendsTrue(inferred) : ExtendsRight(inferred, left, right);
}

// typebox/build/type/extends/extends_left.mjs
function ExtendsLeft(inferred, left, right) {
  return IsAny(left) ? ExtendsAny(inferred, left, right) : IsArray3(left) ? ExtendsArray(inferred, left, left.items, right) : IsBigInt3(left) ? ExtendsBigInt(inferred, left, right) : IsBoolean4(left) ? ExtendsBoolean(inferred, left, right) : IsConstructor3(left) ? ExtendsConstructor(inferred, left.parameters, left.instanceType, right) : IsDependent(left) ? ExtendsDependent(inferred, left.if, left.then, left.else, right) : IsEnum2(left) ? ExtendsEnum(inferred, left.enum, right) : IsFunction3(left) ? ExtendsFunction(inferred, left.parameters, left.returnType, right) : IsInteger3(left) ? ExtendsInteger(inferred, left, right) : IsIntersect(left) ? ExtendsIntersect(inferred, left.allOf, right) : IsLiteral(left) ? ExtendsLiteral(inferred, left, right) : IsNever(left) ? ExtendsNever(inferred, left, right) : IsNull3(left) ? ExtendsNull(inferred, left, right) : IsNumber4(left) ? ExtendsNumber(inferred, left, right) : IsObject3(left) ? ExtendsObject(inferred, left.properties, right) : IsRecord(left) ? ExtendsRecord(inferred, RecordPattern(left), RecordValue(left), right) : IsString4(left) ? ExtendsString(inferred, left, right) : IsSymbol3(left) ? ExtendsSymbol(inferred, left, right) : IsTemplateLiteral(left) ? ExtendsTemplateLiteral(inferred, left.pattern, right) : IsTuple(left) ? ExtendsTuple(inferred, left.items, right) : IsUndefined3(left) ? ExtendsUndefined(inferred, left, right) : IsUnion(left) ? ExtendsUnion2(inferred, left.anyOf, right) : IsUnknown(left) ? ExtendsUnknown(inferred, left, right) : IsVoid(left) ? ExtendsVoid(inferred, left, right) : ExtendsFalse();
}

// typebox/build/type/engine/interface/instantiate.mjs
function InterfaceOperation(heritage, properties4) {
  const result = EvaluateIntersect([...heritage, _Object_(properties4)]);
  return result;
}
function InterfaceAction(heritage, properties4, options) {
  const result = CanInstantiate(heritage) ? exports_memory.Update(InterfaceOperation(heritage, properties4), {}, options) : InterfaceDeferred(heritage, properties4, options);
  return result;
}
function InterfaceInstantiate(context, state2, heritage, properties4, options) {
  const instantiatedHeritage = InstantiateTypes(context, state2, heritage);
  const instantiatedProperties = InstantiateProperties(context, state2, properties4);
  return InterfaceAction(instantiatedHeritage, instantiatedProperties, options);
}

// typebox/build/type/action/interface.mjs
function InterfaceDeferred(heritage, properties4, options = {}) {
  return Deferred("Interface", [heritage, properties4], options);
}
function IsInterfaceDeferred(value) {
  return IsSchema2(value) && exports_guard.HasPropertyKey(value, "action") && exports_guard.IsEqual(value.action, "Interface");
}

// typebox/build/type/engine/cyclic/check.mjs
function FromRef(stack, context, ref4) {
  return stack.includes(ref4) ? true : FromType3([...stack, ref4], context, context[ref4]);
}
function FromProperties(stack, context, properties4) {
  const types2 = PropertyValues(properties4);
  return FromTypes2(stack, context, types2);
}
function FromTypes2(stack, context, types2) {
  return exports_guard.ShiftLeft(types2, (left, right) => FromType3(stack, context, left) ? true : FromTypes2(stack, context, right), () => false);
}
function FromType3(stack, context, type3) {
  return IsRef2(type3) ? FromRef(stack, context, type3.$ref) : IsArray3(type3) ? FromType3(stack, context, type3.items) : IsConstructor3(type3) ? FromTypes2(stack, context, [...type3.parameters, type3.instanceType]) : IsFunction3(type3) ? FromTypes2(stack, context, [...type3.parameters, type3.returnType]) : IsInterfaceDeferred(type3) ? FromProperties(stack, context, type3.parameters[1]) : IsIntersect(type3) ? FromTypes2(stack, context, type3.allOf) : IsObject3(type3) ? FromProperties(stack, context, type3.properties) : IsUnion(type3) ? FromTypes2(stack, context, type3.anyOf) : IsTuple(type3) ? FromTypes2(stack, context, type3.items) : IsRecord(type3) ? FromType3(stack, context, RecordValue(type3)) : false;
}
function CyclicCheck(stack, context, type3) {
  const result = FromType3(stack, context, type3);
  return result;
}

// typebox/build/type/engine/cyclic/candidates.mjs
function ResolveCandidateKeys(context, keys) {
  return keys.reduce((result, left) => {
    return CyclicCheck([left], context, context[left]) ? [...result, left] : result;
  }, []);
}
function CyclicCandidates(context) {
  const keys = PropertyKeys(context);
  const result = ResolveCandidateKeys(context, keys);
  return result;
}
// typebox/build/type/engine/cyclic/dependencies.mjs
function FromRef2(context, ref4, result) {
  return result.includes(ref4) ? result : (ref4 in context) ? FromType4(context, context[ref4], [...result, ref4]) : Unreachable();
}
function FromProperties2(context, properties4, result) {
  const types2 = PropertyValues(properties4);
  return FromTypes3(context, types2, result);
}
function FromTypes3(context, types2, result) {
  return types2.reduce((result2, left) => {
    return FromType4(context, left, result2);
  }, result);
}
function FromType4(context, type3, result) {
  return IsRef2(type3) ? FromRef2(context, type3.$ref, result) : IsArray3(type3) ? FromType4(context, type3.items, result) : IsConstructor3(type3) ? FromTypes3(context, [...type3.parameters, type3.instanceType], result) : IsFunction3(type3) ? FromTypes3(context, [...type3.parameters, type3.returnType], result) : IsInterfaceDeferred(type3) ? FromProperties2(context, type3.parameters[1], result) : IsIntersect(type3) ? FromTypes3(context, type3.allOf, result) : IsObject3(type3) ? FromProperties2(context, type3.properties, result) : IsUnion(type3) ? FromTypes3(context, type3.anyOf, result) : IsTuple(type3) ? FromTypes3(context, type3.items, result) : IsRecord(type3) ? FromType4(context, RecordValue(type3), result) : result;
}
function CyclicDependencies(context, key, type3) {
  const result = FromType4(context, type3, [key]);
  return result;
}
// typebox/build/type/engine/cyclic/extends.mjs
function FromRef3(_ref) {
  return Any();
}
function FromProperties3(properties4) {
  return exports_guard.Keys(properties4).reduce((result, key) => {
    return { ...result, [key]: FromType5(properties4[key]) };
  }, {});
}
function FromTypes4(types2) {
  return types2.reduce((result, left) => {
    return [...result, FromType5(left)];
  }, []);
}
function FromType5(type3) {
  return IsRef2(type3) ? FromRef3(type3.$ref) : IsArray3(type3) ? _Array_(FromType5(type3.items), ArrayOptions(type3)) : IsConstructor3(type3) ? Constructor(FromTypes4(type3.parameters), FromType5(type3.instanceType)) : IsFunction3(type3) ? _Function_(FromTypes4(type3.parameters), FromType5(type3.returnType)) : IsIntersect(type3) ? Intersect(FromTypes4(type3.allOf)) : IsObject3(type3) ? _Object_(FromProperties3(type3.properties)) : IsRecord(type3) ? Record(RecordKey(type3), FromType5(RecordValue(type3))) : IsUnion(type3) ? Union(FromTypes4(type3.anyOf)) : IsTuple(type3) ? Tuple(FromTypes4(type3.items)) : type3;
}
function CyclicAnyFromParameters(defs2, ref4) {
  return ref4 in defs2 ? FromType5(defs2[ref4]) : Unknown();
}
function CyclicExtends(type3) {
  return CyclicAnyFromParameters(type3.$defs, type3.$ref);
}
// typebox/build/type/engine/cyclic/instantiate.mjs
function CyclicInterface(context, heritage, properties4) {
  const instantiatedHeritage = InstantiateTypes(context, State([], []), heritage);
  const instantiatedProperties = InstantiateProperties({}, State([], []), properties4);
  const evaluatedInterface = EvaluateIntersect([...instantiatedHeritage, _Object_(instantiatedProperties)]);
  return evaluatedInterface;
}
function CyclicDefinitions(context, dependencies3) {
  const keys = exports_guard.Keys(context).filter((key) => dependencies3.includes(key));
  return keys.reduce((result, key) => {
    const type3 = context[key];
    const instantiatedType = IsInterfaceDeferred(type3) ? CyclicInterface(context, type3.parameters[0], type3.parameters[1]) : type3;
    return { ...result, [key]: instantiatedType };
  }, {});
}
function InstantiateCyclic(context, ref4, type3) {
  const dependencies3 = CyclicDependencies(context, ref4, type3);
  const definitions = CyclicDefinitions(context, dependencies3);
  const result = Cyclic(definitions, ref4);
  return result;
}
// typebox/build/type/engine/cyclic/target.mjs
function Resolve(defs2, ref4) {
  return ref4 in defs2 ? IsRef2(defs2[ref4]) ? Resolve(defs2, defs2[ref4].$ref) : defs2[ref4] : Never();
}
function CyclicTarget(defs2, ref4) {
  const result = Resolve(defs2, ref4);
  return result;
}
// typebox/build/type/extends/extends.mjs
function Canonical(type3) {
  return IsCyclic(type3) ? CyclicExtends(type3) : IsUnsafe(type3) ? Unknown() : type3;
}
function Extends(inferred, left, right) {
  const canonicalLeft = Canonical(left);
  const canonicalRight = Canonical(right);
  return ExtendsLeft(inferred, canonicalLeft, canonicalRight);
}
// typebox/build/type/engine/evaluate/compare.mjs
var CompareResultEqual = 0;
var CompareResultDisjoint = 1;
var CompareResultLeftInside = 2;
var CompareResultRightInside = 3;
function Compare(left, right) {
  const extendsCheck = [Extends({}, left, right), Extends({}, right, left)];
  return exports_result.IsExtendsTrueLike(extendsCheck[0]) && exports_result.IsExtendsTrueLike(extendsCheck[1]) ? CompareResultEqual : exports_result.IsExtendsTrueLike(extendsCheck[0]) && exports_result.IsExtendsFalse(extendsCheck[1]) ? CompareResultLeftInside : exports_result.IsExtendsFalse(extendsCheck[0]) && exports_result.IsExtendsTrueLike(extendsCheck[1]) ? CompareResultRightInside : CompareResultDisjoint;
}

// typebox/build/type/engine/evaluate/broaden.mjs
function BroadenFilter(type3, types2, result = [], all = types2) {
  return exports_guard.ShiftLeft(types2, (left, right) => {
    const compare = Compare(type3, left);
    return exports_guard.IsEqual(compare, CompareResultLeftInside) || exports_guard.IsEqual(compare, CompareResultEqual) ? all : exports_guard.IsEqual(compare, CompareResultDisjoint) ? BroadenFilter(type3, right, [...result, left], all) : BroadenFilter(type3, right, result, all);
  }, () => [...result, type3]);
}
function BroadenType(type3, types2, result) {
  const evaluated = EvaluateType(type3);
  return IsAny(evaluated) ? [evaluated] : IsUnknown(evaluated) ? [evaluated] : IsNever(evaluated) ? BroadenTypes(types2, result) : IsObject3(evaluated) ? BroadenTypes(types2, [...result, evaluated]) : BroadenTypes(types2, BroadenFilter(evaluated, result));
}
function BroadenTypes(types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => BroadenType(left, right, result), () => result);
}
function Broaden(types2) {
  const broadened = BroadenTypes(types2);
  const flattened = Flatten(broadened);
  return flattened;
}
// typebox/build/type/engine/evaluate/instantiate.mjs
function EvaluateAction(type3, options) {
  const result = exports_memory.Update(EvaluateType(type3), {}, options);
  return result;
}
function EvaluateInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return EvaluateAction(instantiatedType, options);
}
// typebox/build/type/engine/call/distribute_arguments.mjs
function CollectDistributionNames(expression, result = []) {
  return IsDeferred(expression) && exports_guard.IsEqual(expression.action, "Conditional") ? IsRef2(expression.parameters[0]) ? CollectDistributionNames(expression.parameters[2], CollectDistributionNames(expression.parameters[3], [...result, expression.parameters[0]["$ref"]])) : CollectDistributionNames(expression.parameters[2], CollectDistributionNames(expression.parameters[3], result)) : IsDeferred(expression) && exports_guard.IsEqual(expression.action, "Mapped") ? IsDeferred(expression.parameters[1]) && exports_guard.IsEqual(expression.parameters[1].action, "KeyOf") && IsRef2(expression.parameters[1].parameters[0]) ? [...result, expression.parameters[1].parameters[0]["$ref"]] : result : result;
}
function BuildDistributionArray(parameters, names2) {
  return parameters.reduce((result, left) => [...result, names2.includes(left.name)], []);
}
function ZipDistributionArray(arguments_, distributionArray, result = []) {
  return exports_guard.ShiftLeft(arguments_, (argumentLeft, argumentRight) => exports_guard.ShiftLeft(distributionArray, (booleanLeft, booleanRight) => ZipDistributionArray(argumentRight, booleanRight, [...result, [booleanLeft, argumentLeft]]), () => result), () => result);
}
function CanonicalArgument(type3) {
  return IsTemplateLiteral(type3) ? EvaluateTemplateLiteral(type3.pattern) : IsEnum2(type3) ? EvaluateEnum(type3.enum) : type3;
}
function Expand(type3) {
  const canonicalArgument = CanonicalArgument(type3);
  return IsUnion(canonicalArgument) ? [...canonicalArgument.anyOf] : [canonicalArgument];
}
function Append(current, type3) {
  return current.reduce((result, left) => [...result, [...left, type3]], []);
}
function Cross(current, variants) {
  return variants.reduce((result, left) => {
    return [...result, ...Append(current, left)];
  }, []);
}
function Distribute2(zipped) {
  return zipped.reduce((result, left) => {
    return exports_guard.IsEqual(left[0], true) ? Cross(result, Expand(left[1])) : Cross(result, [left[1]]);
  }, [[]]);
}
function DistributeArguments(parameters, arguments_, expression) {
  const distributionNames = CollectDistributionNames(expression);
  const distributionArray = BuildDistributionArray(parameters, distributionNames);
  const zippedArguments = ZipDistributionArray(arguments_, distributionArray);
  return IsDeferred(expression) && exports_guard.IsEqual(expression.action, "Conditional") ? Distribute2(zippedArguments) : IsDeferred(expression) && exports_guard.IsEqual(expression.action, "Mapped") ? Distribute2(zippedArguments) : [arguments_];
}

// typebox/build/type/engine/call/resolve_target.mjs
function FromNotResolvable() {
  return ["(not-resolvable)", Never()];
}
function FromNotGeneric() {
  return ["(not-generic)", Never()];
}
function FromGeneric(name, parameters, expression) {
  return [name, Generic(parameters, expression)];
}
function FromRef4(context, ref4, arguments_) {
  return ref4 in context ? FromType6(context, ref4, context[ref4], arguments_) : FromNotResolvable();
}
function FromType6(context, name, target2, arguments_) {
  return IsGeneric(target2) ? FromGeneric(name, target2.parameters, target2.expression) : IsRef2(target2) ? FromRef4(context, target2.$ref, arguments_) : FromNotGeneric();
}
function ResolveTarget(context, target2, arguments_) {
  return FromType6(context, "(anonymous)", target2, arguments_);
}

// typebox/build/type/engine/call/resolve_arguments.mjs
function AssertArgumentExtends(name, type3, extends_) {
  if (IsInfer(type3) || IsCall(type3) || exports_result.IsExtendsTrueLike(Extends({}, type3, extends_)))
    return;
  const cause = { parameter: name, expect: extends_, actual: type3 };
  throw new Error(`Argument for parameter ${name} does not satisfy constraint`, { cause });
}
function BindArgument(context, state2, name, extends_, type3) {
  const instantiatedArgument = InstantiateType(context, state2, type3);
  AssertArgumentExtends(name, instantiatedArgument, extends_);
  return exports_memory.Assign(context, { [name]: instantiatedArgument });
}
function BindArguments(context, state2, parameterLeft, parameterRight, arguments_) {
  const instantiatedExtends = InstantiateType(context, state2, parameterLeft.extends);
  const instantiatedEquals = InstantiateType(context, state2, parameterLeft.equals);
  return exports_guard.ShiftLeft(arguments_, (left, right) => BindParameters(BindArgument(context, state2, parameterLeft["name"], instantiatedExtends, left), state2, parameterRight, right), () => BindParameters(BindArgument(context, state2, parameterLeft["name"], instantiatedExtends, instantiatedEquals), state2, parameterRight, []));
}
function BindParameters(context, state2, parameters, arguments_) {
  return exports_guard.ShiftLeft(parameters, (left, right) => BindArguments(context, state2, left, right, arguments_), () => context);
}
function ResolveArgumentsContext(context, state2, parameters, arguments_) {
  return BindParameters(context, state2, parameters, arguments_);
}

// typebox/build/type/engine/call/instantiate.mjs
var instantiationDepth = 0;
var instantiationCount = 0;
function InstantiationAssert() {
  if (exports_guard.IsLessThan(instantiationCount, exports_settings.Get().maxInstantiationCount))
    return;
  throw Error("Type instantiation is excessively deep and possibly infinite");
}
function InstantiationIncrement() {
  InstantiationAssert();
  instantiationCount++;
  instantiationDepth++;
}
function InstantiationDecrement() {
  instantiationDepth--;
  if (exports_guard.IsEqual(instantiationDepth, 0))
    instantiationCount = 0;
}
function Peek(state2) {
  const result = exports_guard.IsGreaterThan(state2.callstack.length, 0) ? state2.callstack[state2.callstack.length - 1] : "";
  return result;
}
function IsTailCall(state2, name) {
  const result = exports_guard.IsEqual(Peek(state2), name);
  return result;
}
function CallDispatch(context, state2, target2, parameters, expression, arguments_) {
  InstantiationIncrement();
  try {
    const argumentsContext = ResolveArgumentsContext(context, state2, parameters, arguments_);
    const returnType = InstantiateType(argumentsContext, State([...state2["callstack"], target2["$ref"]], state2["visited"]), expression);
    return InstantiateType(argumentsContext, State([], []), returnType);
  } finally {
    InstantiationDecrement();
  }
}
function CallDistributed(context, state2, target2, parameters, expression, distributedArguments) {
  return distributedArguments.reduce((result, arguments_) => {
    const returnType = CallDispatch(context, state2, target2, parameters, expression, arguments_);
    return [...result, returnType];
  }, []);
}
function CallImmediate(context, state2, target2, parameters, expression, arguments_) {
  const distributedArguments = DistributeArguments(parameters, arguments_, expression);
  const returnTypes = CallDistributed(context, state2, target2, parameters, expression, distributedArguments);
  const result = exports_guard.IsEqual(returnTypes.length, 1) ? returnTypes[0] : EvaluateUnion(returnTypes);
  return result;
}
function CallInstantiate(context, state2, target2, arguments_) {
  const instantiatedArguments = InstantiateTypes(context, state2, arguments_);
  const resolved2 = ResolveTarget(context, target2, arguments_);
  const name = resolved2[0];
  const type3 = resolved2[1];
  const result = IsGeneric(type3) ? IsTailCall(state2, name) ? CallConstruct(Ref2(name), instantiatedArguments) : CallImmediate(context, state2, Ref2(name), type3.parameters, type3.expression, instantiatedArguments) : CallConstruct(target2, instantiatedArguments);
  return result;
}

// typebox/build/type/types/call.mjs
function CallConstruct(target2, arguments_) {
  return exports_memory.Create({ ["~kind"]: "Call" }, { type: "call", target: target2, arguments: arguments_ }, {});
}
function IsCall(value) {
  return IsKind(value, "Call");
}

// typebox/build/type/engine/immutable/instantiate_remove.mjs
function RemoveImmutableOperation(type3) {
  return exports_memory.Discard(type3, ["~immutable"]);
}
function RemoveImmutableAction(type3, options) {
  const result = exports_memory.Update(RemoveImmutableOperation(type3), {}, options);
  return result;
}
function RemoveImmutableInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return RemoveImmutableAction(instantiatedType, options);
}

// typebox/build/type/engine/intrinsics/mapping.mjs
function ApplyMapping(mapping, value) {
  return mapping(value);
}

// typebox/build/type/engine/intrinsics/from_literal.mjs
function FromLiteral3(mapping, value) {
  return exports_guard.IsString(value) ? Literal(ApplyMapping(mapping, value)) : Literal(value);
}

// typebox/build/type/engine/intrinsics/from_template_literal.mjs
function FromTemplateLiteral(mapping, pattern3) {
  const evaluated = EvaluateTemplateLiteral(pattern3);
  const result = FromType7(mapping, evaluated);
  return result;
}

// typebox/build/type/engine/intrinsics/from_union.mjs
function FromUnion2(mapping, types2) {
  const result = types2.map((type3) => FromType7(mapping, type3));
  return Union(result);
}

// typebox/build/type/engine/intrinsics/from_type.mjs
function FromType7(mapping, type3) {
  return IsLiteral(type3) ? FromLiteral3(mapping, type3.const) : IsTemplateLiteral(type3) ? FromTemplateLiteral(mapping, type3.pattern) : IsUnion(type3) ? FromUnion2(mapping, type3.anyOf) : type3;
}

// typebox/build/type/action/capitalize.mjs
function CapitalizeDeferred(type3, options = {}) {
  return Deferred("Capitalize", [type3], options);
}

// typebox/build/type/action/lowercase.mjs
function LowercaseDeferred(type3, options = {}) {
  return Deferred("Lowercase", [type3], options);
}

// typebox/build/type/action/uncapitalize.mjs
function UncapitalizeDeferred(type3, options = {}) {
  return Deferred("Uncapitalize", [type3], options);
}

// typebox/build/type/action/uppercase.mjs
function UppercaseDeferred(type3, options = {}) {
  return Deferred("Uppercase", [type3], options);
}

// typebox/build/type/engine/intrinsics/instantiate.mjs
var CapitalizeMapping = (input) => input[0].toUpperCase() + input.slice(1);
var LowercaseMapping = (input) => input.toLowerCase();
var UncapitalizeMapping = (input) => input[0].toLowerCase() + input.slice(1);
var UppercaseMapping = (input) => input.toUpperCase();
function CapitalizeAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType7(CapitalizeMapping, type3), {}, options) : CapitalizeDeferred(type3, options);
  return result;
}
function LowercaseAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType7(LowercaseMapping, type3), {}, options) : LowercaseDeferred(type3, options);
  return result;
}
function UncapitalizeAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType7(UncapitalizeMapping, type3), {}, options) : UncapitalizeDeferred(type3, options);
  return result;
}
function UppercaseAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType7(UppercaseMapping, type3), {}, options) : UppercaseDeferred(type3, options);
  return result;
}
function CapitalizeInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return CapitalizeAction(instantiatedType, options);
}
function LowercaseInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return LowercaseAction(instantiatedType, options);
}
function UncapitalizeInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return UncapitalizeAction(instantiatedType, options);
}
function UppercaseInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return UppercaseAction(instantiatedType, options);
}

// typebox/build/type/action/conditional.mjs
function ConditionalDeferred(left, right, true_, false_, options = {}) {
  return Deferred("Conditional", [left, right, true_, false_], options);
}

// typebox/build/type/engine/conditional/instantiate.mjs
function ConditionalOperation(context, state2, left, right, true_, false_) {
  const extendsResult = Extends(context, left, right);
  return exports_result.IsExtendsUnion(extendsResult) ? Union([InstantiateType(extendsResult.inferred, state2, true_), InstantiateType(context, state2, false_)]) : exports_result.IsExtendsTrue(extendsResult) ? InstantiateType(extendsResult.inferred, state2, true_) : InstantiateType(context, state2, false_);
}
function ConditionalAction(context, state2, left, right, true_, false_, options) {
  const result = CanInstantiate([left, right]) ? exports_memory.Update(ConditionalOperation(context, state2, left, right, true_, false_), {}, options) : ConditionalDeferred(left, right, true_, false_, options);
  return result;
}
function ConditionalInstantiate(context, state2, left, right, true_, false_, options) {
  const instantiatedLeft = InstantiateType(context, state2, left);
  const instantiatedRight = InstantiateType(context, state2, right);
  return ConditionalAction(context, state2, instantiatedLeft, instantiatedRight, true_, false_, options);
}
// typebox/build/type/action/constructor_parameters.mjs
function ConstructorParametersDeferred(type3, options = {}) {
  return Deferred("ConstructorParameters", [type3], options);
}

// typebox/build/type/engine/constructor_parameters/instantiate.mjs
function ConstructorParametersOperation(type3) {
  const parameters = IsConstructor3(type3) ? type3["parameters"] : [];
  const instantiatedParameters = InstantiateElements({}, State([], []), parameters);
  const result = Tuple(instantiatedParameters);
  return result;
}
function ConstructorParametersAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(ConstructorParametersOperation(type3), {}, options) : ConstructorParametersDeferred(type3, options);
  return result;
}
function ConstructorParametersInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return ConstructorParametersAction(instantiatedType, options);
}

// typebox/build/type/action/exclude.mjs
function ExcludeDeferred(left, right, options = {}) {
  return Deferred("Exclude", [left, right], options);
}

// typebox/build/type/engine/exclude/instantiate.mjs
function ExcludeAction(left, right, options) {
  const result = CanInstantiate([left, right]) ? exports_memory.Update(ExcludeOperation(left, right), {}, options) : ExcludeDeferred(left, right, options);
  return result;
}
function ExcludeInstantiate(context, state2, left, right, options) {
  const instantiatedLeft = InstantiateType(context, state2, left);
  const instantiatedRight = InstantiateType(context, state2, right);
  return ExcludeAction(instantiatedLeft, instantiatedRight, options);
}

// typebox/build/type/action/extract.mjs
function ExtractDeferred(left, right, options = {}) {
  return Deferred("Extract", [left, right], options);
}

// typebox/build/type/engine/extract/operation.mjs
function ExtractType(left, right) {
  const check4 = Extends({}, left, right);
  const result = exports_result.IsExtendsTrueLike(check4) ? [left] : [];
  return result;
}
function ExtractUnion(left, right, result = []) {
  return exports_guard.ShiftLeft(left, (head, tail) => ExtractUnion(tail, right, [...result, ...ExtractType(head, right)]), () => result);
}
function ExtractOperation(left, right) {
  const evaluated = EvaluateType(left);
  const canonical = IsUnion(evaluated) ? evaluated.anyOf : [evaluated];
  const remaining = ExtractUnion(canonical, right);
  const result = EvaluateUnion(remaining);
  return result;
}

// typebox/build/type/engine/extract/instantiate.mjs
function ExtractAction(left, right, options) {
  const result = CanInstantiate([left, right]) ? exports_memory.Update(ExtractOperation(left, right), {}, options) : ExtractDeferred(left, right, options);
  return result;
}
function ExtractInstantiate(context, state2, left, right, options) {
  const instantiatedLeft = InstantiateType(context, state2, left);
  const instantiatedRight = InstantiateType(context, state2, right);
  return ExtractAction(instantiatedLeft, instantiatedRight, options);
}

// typebox/build/type/action/indexed.mjs
function IndexDeferred(type3, indexer, options = {}) {
  return Deferred("Index", [type3, indexer], options);
}

// typebox/build/type/engine/object/from_cyclic.mjs
function FromCyclic(defs2, ref4) {
  const target2 = CyclicTarget(defs2, ref4);
  const result = FromType8(target2);
  return result;
}

// typebox/build/type/engine/object/from_dependent.mjs
function FromDependent(if_, then_, else_) {
  const evaluated = EvaluateDependent(if_, then_, else_);
  const result = FromType8(evaluated);
  return result;
}

// typebox/build/type/engine/object/from_intersect.mjs
function CollapseIntersectProperties(left, right) {
  const leftKeys = exports_guard.Keys(left).filter((key) => !exports_guard.HasPropertyKey(right, key));
  const rightKeys = exports_guard.Keys(right).filter((key) => !exports_guard.HasPropertyKey(left, key));
  const sharedKeys = exports_guard.Keys(left).filter((key) => exports_guard.HasPropertyKey(right, key));
  const leftProperties = leftKeys.reduce((result, key) => ({ ...result, [key]: left[key] }), {});
  const rightProperties = rightKeys.reduce((result, key) => ({ ...result, [key]: right[key] }), {});
  const sharedProperties = sharedKeys.reduce((result, key) => ({ ...result, [key]: EvaluateIntersect([left[key], right[key]]) }), {});
  const unique = exports_memory.Assign(leftProperties, rightProperties);
  const shared = exports_memory.Assign(unique, sharedProperties);
  return shared;
}
function FromIntersect(types2) {
  return types2.reduce((result, left) => {
    return CollapseIntersectProperties(result, FromType8(left));
  }, {});
}

// typebox/build/type/engine/object/from_object.mjs
function FromObject5(properties4) {
  return properties4;
}

// typebox/build/type/engine/object/from_tuple.mjs
function FromTuple(types2) {
  const object2 = TupleToObject(Tuple(types2));
  const result = FromType8(object2);
  return result;
}

// typebox/build/type/engine/object/from_union.mjs
function CollapseUnionProperties(left, right) {
  const sharedKeys = exports_guard.Keys(left).filter((key) => (key in right));
  const result = sharedKeys.reduce((result2, key) => {
    return { ...result2, [key]: EvaluateUnion([left[key], right[key]]) };
  }, {});
  return result;
}
function ReduceVariants(types2, result) {
  return exports_guard.ShiftLeft(types2, (left, right) => ReduceVariants(right, CollapseUnionProperties(result, FromType8(left))), () => result);
}
function FromUnion3(types2) {
  return exports_guard.ShiftLeft(types2, (left, right) => ReduceVariants(right, FromType8(left)), () => Unreachable());
}

// typebox/build/type/engine/object/from_type.mjs
function FromType8(type3) {
  return IsCyclic(type3) ? FromCyclic(type3.$defs, type3.$ref) : IsDependent(type3) ? FromDependent(type3.if, type3.then, type3.else) : IsIntersect(type3) ? FromIntersect(type3.allOf) : IsUnion(type3) ? FromUnion3(type3.anyOf) : IsTuple(type3) ? FromTuple(type3.items) : IsObject3(type3) ? FromObject5(type3.properties) : {};
}

// typebox/build/type/engine/object/collapse.mjs
function CollapseToObject(type3) {
  const properties4 = FromType8(type3);
  const result = _Object_(properties4);
  return result;
}
// typebox/build/type/engine/helpers/keys.mjs
var integerKeyPattern = new RegExp("^(?:0|[1-9][0-9]*)$");
function ConvertToIntegerKey(value) {
  const normal = `${value}`;
  return integerKeyPattern.test(normal) ? parseInt(normal) : value;
}

// typebox/build/type/engine/indexed/from_array.mjs
function NormalizeLiteral(value) {
  return Literal(ConvertToIntegerKey(value));
}
function NormalizeIndexerTypes(types2) {
  return types2.map((type3) => NormalizeIndexer(type3));
}
function NormalizeIndexer(type3) {
  return IsIntersect(type3) ? Intersect(NormalizeIndexerTypes(type3.allOf)) : IsUnion(type3) ? Union(NormalizeIndexerTypes(type3.anyOf)) : IsLiteral(type3) ? NormalizeLiteral(type3.const) : type3;
}
function FromArray4(type3, indexer) {
  const normalizedIndexer = NormalizeIndexer(indexer);
  const check4 = Extends({}, normalizedIndexer, Number2());
  const result = exports_result.IsExtendsTrueLike(check4) ? type3 : IsLiteral(indexer) && exports_guard.IsEqual(indexer.const, "length") ? Number2() : Never();
  return result;
}

// typebox/build/type/engine/indexable/from_cyclic.mjs
function FromCyclic2(defs2, ref4) {
  const target2 = CyclicTarget(defs2, ref4);
  const result = FromType9(target2);
  return result;
}

// typebox/build/type/engine/indexable/from_dependent.mjs
function FromDependent2(if_, then_, else_) {
  const evaluated = EvaluateDependent(if_, then_, else_);
  const result = FromType9(evaluated);
  return result;
}

// typebox/build/type/engine/indexable/from_enum.mjs
function FromEnum(values) {
  const evaluated = EvaluateEnum(values);
  const result = FromType9(evaluated);
  return result;
}

// typebox/build/type/engine/indexable/from_intersect.mjs
function FromIntersect2(types2) {
  const evaluated = EvaluateIntersect(types2);
  const result = FromType9(evaluated);
  return result;
}

// typebox/build/type/engine/indexable/from_literal.mjs
function FromLiteral4(value) {
  const result = [`${value}`];
  return result;
}

// typebox/build/type/engine/indexable/from_template_literal.mjs
function FromTemplateLiteral2(pattern3) {
  const evaluated = EvaluateTemplateLiteral(pattern3);
  const result = FromType9(evaluated);
  return result;
}

// typebox/build/type/engine/indexable/from_union.mjs
function FromUnion4(types2) {
  return types2.reduce((result, left) => {
    return [...result, ...FromType9(left)];
  }, []);
}

// typebox/build/type/engine/indexable/from_type.mjs
function FromType9(type3) {
  return IsCyclic(type3) ? FromCyclic2(type3.$defs, type3.$ref) : IsDependent(type3) ? FromDependent2(type3.if, type3.then, type3.else) : IsEnum2(type3) ? FromEnum(type3.enum) : IsIntersect(type3) ? FromIntersect2(type3.allOf) : IsLiteral(type3) ? FromLiteral4(type3.const) : IsTemplateLiteral(type3) ? FromTemplateLiteral2(type3.pattern) : IsUnion(type3) ? FromUnion4(type3.anyOf) : [];
}

// typebox/build/type/engine/indexable/to_indexable_keys.mjs
function ToIndexableKeys(type3) {
  const result = FromType9(type3);
  return result;
}

// typebox/build/type/engine/this/expand_this.mjs
function FromTypes5(properties4, types2) {
  return types2.map((type3) => FromType10(properties4, type3));
}
function FromType10(properties4, type3) {
  return IsArray3(type3) ? _Array_(FromType10(properties4, type3.items)) : IsConstructor3(type3) ? Constructor(FromTypes5(properties4, type3.parameters), FromType10(properties4, type3.instanceType)) : IsFunction3(type3) ? _Function_(FromTypes5(properties4, type3.parameters), FromType10(properties4, type3.returnType)) : IsTuple(type3) ? Tuple(FromTypes5(properties4, type3.items)) : IsUnion(type3) ? Union(FromTypes5(properties4, type3.anyOf)) : IsIntersect(type3) ? Intersect(FromTypes5(properties4, type3.allOf)) : IsThis(type3) ? _Object_(properties4) : type3;
}
function ExpandThis(properties4, type3) {
  const result = FromType10(properties4, type3);
  return result;
}

// typebox/build/type/engine/indexed/from_object.mjs
function IndexProperty(properties4, key) {
  const selectedType = key in properties4 ? properties4[key] : Never();
  const result = ExpandThis(properties4, selectedType);
  return result;
}
function IndexProperties(properties4, keys) {
  return keys.reduce((result, left) => {
    return [...result, IndexProperty(properties4, left)];
  }, []);
}
function FromIndexer(properties4, indexer) {
  const keys = ToIndexableKeys(indexer);
  const variants = IndexProperties(properties4, keys);
  const result = EvaluateUnion(variants);
  return result;
}
var NumericKeyPattern = new RegExp(IntegerKey);
function NumericKeys(keys) {
  const result = keys.filter((key) => NumericKeyPattern.test(key));
  return result;
}
function FromIndexerNumber(properties4) {
  const keys = PropertyKeys(properties4);
  const numericKeys = NumericKeys(keys);
  const variants = IndexProperties(properties4, numericKeys);
  const result = EvaluateUnion(variants);
  return result;
}
function FromObject6(properties4, indexer) {
  const result = IsNumber4(indexer) ? FromIndexerNumber(properties4) : FromIndexer(properties4, indexer);
  return result;
}

// typebox/build/type/engine/indexed/array_indexer.mjs
function ConvertLiteral(value) {
  return Literal(ConvertToIntegerKey(value));
}
function ArrayIndexerTypes(types2) {
  return types2.map((type3) => FormatArrayIndexer(type3));
}
function FormatArrayIndexer(type3) {
  return IsIntersect(type3) ? Intersect(ArrayIndexerTypes(type3.allOf)) : IsUnion(type3) ? Union(ArrayIndexerTypes(type3.anyOf)) : IsLiteral(type3) ? ConvertLiteral(type3.const) : type3;
}

// typebox/build/type/engine/indexed/from_tuple.mjs
function IndexElementsWithIndexer(types2, indexer) {
  return types2.reduceRight((result, right, index3) => {
    const check4 = Extends({}, Literal(index3), indexer);
    return exports_result.IsExtendsTrueLike(check4) ? [right, ...result] : result;
  }, []);
}
function FromTupleWithIndexer(types2, indexer) {
  const formattedArrayIndexer = FormatArrayIndexer(indexer);
  const elements = IndexElementsWithIndexer(types2, formattedArrayIndexer);
  return EvaluateUnionFast(elements);
}
function FromTupleWithoutIndexer(types2) {
  return EvaluateUnionFast(types2);
}
function FromTuple2(types2, indexer) {
  return IsLiteral(indexer) && exports_guard.IsEqual(indexer.const, "length") ? Literal(types2.length) : IsNumber4(indexer) || IsInteger3(indexer) ? FromTupleWithoutIndexer(types2) : FromTupleWithIndexer(types2, indexer);
}

// typebox/build/type/engine/indexed/from_type.mjs
function FromType11(type3, indexer) {
  return IsArray3(type3) ? FromArray4(type3.items, indexer) : IsObject3(type3) ? FromObject6(type3.properties, indexer) : IsTuple(type3) ? FromTuple2(type3.items, indexer) : Never();
}

// typebox/build/type/engine/indexed/instantiate.mjs
function NormalizeType(type3) {
  const result = IsCyclic(type3) || IsDependent(type3) || IsIntersect(type3) || IsUnion(type3) ? CollapseToObject(type3) : type3;
  return result;
}
function IndexAction(type3, indexer, options) {
  const result = CanInstantiate([type3, indexer]) ? exports_memory.Update(FromType11(NormalizeType(type3), indexer), {}, options) : IndexDeferred(type3, indexer, options);
  return result;
}
function IndexInstantiate(context, state2, type3, indexer, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  const instantiatedIndexer = InstantiateType(context, state2, indexer);
  return IndexAction(instantiatedType, instantiatedIndexer, options);
}

// typebox/build/type/action/instance_type.mjs
function InstanceTypeDeferred(type3, options = {}) {
  return Deferred("InstanceType", [type3], options);
}

// typebox/build/type/engine/instance_type/instantiate.mjs
function InstanceTypeOperation(type3) {
  return IsConstructor3(type3) ? type3["instanceType"] : Never();
}
function InstanceTypeAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(InstanceTypeOperation(type3), {}, options) : InstanceTypeDeferred(type3, options);
  return result;
}
function InstanceTypeInstantiate(context, state2, type3, options = {}) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return InstanceTypeAction(instantiatedType, options);
}

// typebox/build/type/action/keyof.mjs
function KeyOfDeferred(type3, options = {}) {
  return Deferred("KeyOf", [type3], options);
}

// typebox/build/type/engine/keyof/from_any.mjs
function FromAny() {
  return Union([Number2(), String2(), Symbol2()]);
}

// typebox/build/type/engine/keyof/from_array.mjs
function FromArray5(_type) {
  return Number2();
}

// typebox/build/type/engine/keyof/from_object.mjs
function FromPropertyKeys(keys) {
  const result = keys.reduce((result2, left) => {
    return IsLiteralValue(left) ? [...result2, Literal(ConvertToIntegerKey(left))] : Unreachable();
  }, []);
  return result;
}
function FromObject7(properties4) {
  const propertyKeys = exports_guard.Keys(properties4);
  const variants = FromPropertyKeys(propertyKeys);
  const result = EvaluateUnionFast(variants);
  return result;
}

// typebox/build/type/engine/keyof/from_record.mjs
function FromRecord2(type3) {
  return RecordKey(type3);
}

// typebox/build/type/engine/keyof/from_tuple.mjs
function FromTuple3(types2) {
  const result = types2.map((_, index3) => Literal(index3));
  return EvaluateUnionFast(result);
}

// typebox/build/type/engine/keyof/from_type.mjs
function FromType12(type3) {
  return IsAny(type3) ? FromAny() : IsArray3(type3) ? FromArray5(type3.items) : IsObject3(type3) ? FromObject7(type3.properties) : IsRecord(type3) ? FromRecord2(type3) : IsTuple(type3) ? FromTuple3(type3.items) : Never();
}

// typebox/build/type/engine/keyof/instantiate.mjs
function NormalizeType2(type3) {
  const result = IsCyclic(type3) || IsDependent(type3) || IsIntersect(type3) || IsUnion(type3) ? CollapseToObject(type3) : type3;
  return result;
}
function KeyOfAction(type3, options) {
  return CanInstantiate([type3]) ? exports_memory.Update(FromType12(NormalizeType2(type3)), {}, options) : KeyOfDeferred(type3, options);
}
function KeyOfInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return KeyOfAction(instantiatedType, options);
}

// typebox/build/type/action/mapped.mjs
function MappedDeferred(identifier2, type3, as, property, options = {}) {
  return Deferred("Mapped", [identifier2, type3, as, property], options);
}

// typebox/build/type/engine/mapped/mapped_variants.mjs
function FromTemplateLiteral3(pattern3) {
  const evaluated = EvaluateTemplateLiteral(pattern3);
  const result = FromType13(evaluated);
  return result;
}
function FromUnion5(types2) {
  return types2.reduce((result, left) => {
    return [...result, ...FromType13(left)];
  }, []);
}
function FromEnum2(values) {
  const evaluated = EvaluateEnum(values);
  const result = FromType13(evaluated);
  return result;
}
function FromLiteral5(value) {
  const result = exports_guard.IsNumber(value) ? [Literal(`${value}`)] : [Literal(value)];
  return result;
}
function FromType13(type3) {
  const result = IsEnum2(type3) ? FromEnum2(type3.enum) : IsLiteral(type3) ? FromLiteral5(type3.const) : IsTemplateLiteral(type3) ? FromTemplateLiteral3(type3.pattern) : IsUnion(type3) ? FromUnion5(type3.anyOf) : [type3];
  return result;
}
function MappedVariants(type3) {
  const result = FromType13(type3);
  return result;
}

// typebox/build/type/engine/mapped/mapped_operation.mjs
function CanonicalAs(instantiatedAs) {
  const result = IsTemplateLiteral(instantiatedAs) ? EvaluateTemplateLiteral(instantiatedAs.pattern) : instantiatedAs;
  return result;
}
function MappedVariant(context, state2, identifier2, variant, as, property) {
  const variantContext = exports_memory.Assign(context, { [identifier2["name"]]: variant });
  const instantiatedAs = InstantiateType(variantContext, state2, as);
  const canonicalAs = CanonicalAs(instantiatedAs);
  const instantiatedProperty = InstantiateType(variantContext, state2, property);
  return IsLiteralNumber(canonicalAs) || IsLiteralString(canonicalAs) ? { [canonicalAs.const]: instantiatedProperty } : {};
}
function MappedProperties(context, state2, identifier2, variants, as, property) {
  return variants.reduce((result, left) => {
    return [...result, MappedVariant(context, state2, identifier2, left, as, property)];
  }, []);
}
function MappedObjects(properties4) {
  return properties4.reduce((result, left) => {
    return [...result, _Object_(left)];
  }, []);
}
function MappedOperation(context, state2, identifier2, type3, as, property) {
  const variants = MappedVariants(type3);
  const mappedProperties = MappedProperties(context, state2, identifier2, variants, as, property);
  const mappedObjects = MappedObjects(mappedProperties);
  const result = EvaluateIntersect(mappedObjects);
  return result;
}

// typebox/build/type/engine/mapped/instantiate.mjs
function MappedAction(context, state2, identifier2, type3, as, property, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(MappedOperation(context, state2, identifier2, type3, as, property), {}, options) : MappedDeferred(identifier2, type3, as, property, options);
  return result;
}
function MappedInstantiate(context, state2, identifier2, type3, as, property, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return MappedAction(context, state2, identifier2, instantiatedType, as, property, options);
}

// typebox/build/type/engine/module/instantiate.mjs
function InstantiateCyclics(context, declarations, cyclicKeys) {
  const declarationContext = exports_memory.Assign(context, declarations);
  const declarationKeys = exports_guard.Keys(declarations).filter((key) => cyclicKeys.includes(key));
  return declarationKeys.reduce((result, key) => {
    return { ...result, [key]: InstantiateCyclic(declarationContext, key, declarations[key]) };
  }, {});
}
function InstantiateNonCyclics(context, declarations, cyclicKeys) {
  const declarationContext = exports_memory.Assign(context, declarations);
  const declarationKeys = exports_guard.Keys(declarations).filter((key) => !cyclicKeys.includes(key));
  return declarationKeys.reduce((result, key) => {
    return { ...result, [key]: InstantiateType(declarationContext, State([], []), declarations[key]) };
  }, {});
}
function InstantiateModule(context, declarations, options) {
  const cyclicCandidates = CyclicCandidates(declarations);
  const instantiatedCyclics = InstantiateCyclics(context, declarations, cyclicCandidates);
  const instantiatedNonCyclics = InstantiateNonCyclics(context, declarations, cyclicCandidates);
  const instantiatedModule = { ...instantiatedCyclics, ...instantiatedNonCyclics };
  return exports_memory.Update(instantiatedModule, {}, options);
}
function ModuleInstantiate(context, _state, declarations, options) {
  const instantiatedModule = InstantiateModule(context, declarations, options);
  return instantiatedModule;
}

// typebox/build/type/action/non_nullable.mjs
function NonNullableDeferred(type3, options = {}) {
  return Deferred("NonNullable", [type3], options);
}

// typebox/build/type/engine/non_nullable/instantiate.mjs
function NonNullableOperation(type3) {
  const excluded = Union([Null(), Undefined()]);
  return ExcludeAction(type3, excluded, {});
}
function NonNullableAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(NonNullableOperation(type3), {}, options) : NonNullableDeferred(type3, options);
  return result;
}
function NonNullableInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return NonNullableAction(instantiatedType, options);
}

// typebox/build/type/action/omit.mjs
function OmitDeferred(type3, indexer, options = {}) {
  return Deferred("Omit", [type3, indexer], options);
}

// typebox/build/type/engine/indexable/to_indexable.mjs
function ToIndexable(type3) {
  const collapsed = CollapseToObject(type3);
  const result = IsObject3(collapsed) ? collapsed.properties : Unreachable();
  return result;
}

// typebox/build/type/engine/omit/from_type.mjs
function FromKeys(properties4, keys) {
  const result = exports_guard.Keys(properties4).reduce((result2, key) => {
    return keys.includes(key) ? result2 : { ...result2, [key]: properties4[key] };
  }, {});
  return result;
}
function FromType14(type3, indexer) {
  const indexable = ToIndexable(type3);
  const indexableKeys = ToIndexableKeys(indexer);
  const omitted = FromKeys(indexable, indexableKeys);
  const result = _Object_(omitted);
  return result;
}

// typebox/build/type/engine/omit/instantiate.mjs
function OmitAction(type3, indexer, options) {
  const result = CanInstantiate([type3, indexer]) ? exports_memory.Update(FromType14(type3, indexer), {}, options) : OmitDeferred(type3, indexer, options);
  return result;
}
function OmitInstantiate(context, state2, type3, indexer, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  const instantiatedIndexer = InstantiateType(context, state2, indexer);
  return OmitAction(instantiatedType, instantiatedIndexer, options);
}

// typebox/build/type/action/parameters.mjs
function ParametersDeferred(type3, options = {}) {
  return Deferred("Parameters", [type3], options);
}

// typebox/build/type/engine/parameters/instantiate.mjs
function ParametersOperation(type3) {
  const parameters = IsFunction3(type3) ? type3["parameters"] : [];
  const instantiatedParameters = InstantiateElements({}, State([], []), parameters);
  const result = Tuple(instantiatedParameters);
  return result;
}
function ParametersAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(ParametersOperation(type3), {}, options) : ParametersDeferred(type3, options);
  return result;
}
function ParametersInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return ParametersAction(instantiatedType, options);
}

// typebox/build/type/action/partial.mjs
function PartialDeferred(type3, options = {}) {
  return Deferred("Partial", [type3], options);
}

// typebox/build/type/engine/partial/from_cyclic.mjs
function FromCyclic3(defs2, ref4) {
  const target2 = CyclicTarget(defs2, ref4);
  const partial = FromType15(target2);
  const result = Cyclic(exports_memory.Assign(defs2, { [ref4]: partial }), ref4);
  return result;
}

// typebox/build/type/engine/partial/from_dependent.mjs
function FromDependent3(if_, then_, else_) {
  const evaluated = EvaluateDependent(if_, then_, else_);
  const result = FromType15(evaluated);
  return result;
}

// typebox/build/type/engine/partial/from_intersect.mjs
function FromIntersect3(types2) {
  const evaluated = EvaluateIntersect(types2);
  const result = FromType15(evaluated);
  return result;
}

// typebox/build/type/engine/partial/from_union.mjs
function FromUnion6(types2) {
  const result = types2.map((type3) => FromType15(type3));
  return Union(result);
}

// typebox/build/type/engine/partial/from_object.mjs
function FromObject8(properties4) {
  const mapped = exports_guard.Keys(properties4).reduce((result2, left) => {
    return { ...result2, [left]: AddOptional(properties4[left]) };
  }, {});
  const result = _Object_(mapped);
  return result;
}

// typebox/build/type/engine/partial/from_type.mjs
function FromType15(type3) {
  return IsCyclic(type3) ? FromCyclic3(type3.$defs, type3.$ref) : IsDependent(type3) ? FromDependent3(type3.if, type3.then, type3.else) : IsIntersect(type3) ? FromIntersect3(type3.allOf) : IsUnion(type3) ? FromUnion6(type3.anyOf) : IsObject3(type3) ? FromObject8(type3.properties) : _Object_({});
}

// typebox/build/type/engine/partial/instantiate.mjs
function PartialAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType15(type3), {}, options) : PartialDeferred(type3, options);
  return result;
}
function PartialInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return PartialAction(instantiatedType, options);
}

// typebox/build/type/action/pick.mjs
function PickDeferred(type3, indexer, options = {}) {
  return Deferred("Pick", [type3, indexer], options);
}

// typebox/build/type/engine/pick/from_type.mjs
function FromKeys2(properties4, keys) {
  const result = exports_guard.Keys(properties4).reduce((result2, key) => {
    return keys.includes(key) ? exports_memory.Assign(result2, { [key]: properties4[key] }) : result2;
  }, {});
  return result;
}
function FromType16(type3, indexer) {
  const indexable = ToIndexable(type3);
  const keys = ToIndexableKeys(indexer);
  const applied = FromKeys2(indexable, keys);
  const result = _Object_(applied);
  return result;
}

// typebox/build/type/engine/pick/instantiate.mjs
function PickAction(type3, indexer, options) {
  const result = CanInstantiate([type3, indexer]) ? exports_memory.Update(FromType16(type3, indexer), {}, options) : PickDeferred(type3, indexer, options);
  return result;
}
function PickInstantiate(context, state2, type3, indexer, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  const instantiatedIndexer = InstantiateType(context, state2, indexer);
  return PickAction(instantiatedType, instantiatedIndexer, options);
}

// typebox/build/type/action/readonly_object.mjs
function ReadonlyObjectDeferred(type3, options = {}) {
  return Deferred("ReadonlyObject", [type3], options);
}

// typebox/build/type/engine/readonly_object/from_array.mjs
function FromArray6(type3) {
  const result = AddImmutable(_Array_(type3));
  return result;
}

// typebox/build/type/engine/readonly_object/from_cyclic.mjs
function FromCyclic4(defs2, ref4) {
  const target2 = CyclicTarget(defs2, ref4);
  const partial = FromType17(target2);
  const result = Cyclic(exports_memory.Assign(defs2, { [ref4]: partial }), ref4);
  return result;
}

// typebox/build/type/engine/readonly_object/from_dependent.mjs
function FromDependent4(if_, then_, else_) {
  const evaluated = EvaluateDependent(if_, then_, else_);
  const result = FromType17(evaluated);
  return result;
}

// typebox/build/type/engine/readonly_object/from_intersect.mjs
function FromIntersect4(types2) {
  const evaluated = EvaluateIntersect(types2);
  const result = FromType17(evaluated);
  return result;
}

// typebox/build/type/engine/readonly_object/from_object.mjs
function FromObject9(properties4) {
  const mapped = exports_guard.Keys(properties4).reduce((result2, left) => {
    return { ...result2, [left]: AddReadonly(properties4[left]) };
  }, {});
  const result = _Object_(mapped);
  return result;
}

// typebox/build/type/engine/readonly_object/from_tuple.mjs
function FromTuple4(types2) {
  const result = AddImmutable(Tuple(types2));
  return result;
}

// typebox/build/type/engine/readonly_object/from_union.mjs
function FromUnion7(types2) {
  const result = types2.map((type3) => FromType17(type3));
  return Union(result);
}

// typebox/build/type/engine/readonly_object/from_type.mjs
function FromType17(type3) {
  return IsArray3(type3) ? FromArray6(type3.items) : IsCyclic(type3) ? FromCyclic4(type3.$defs, type3.$ref) : IsDependent(type3) ? FromDependent4(type3.if, type3.then, type3.else) : IsIntersect(type3) ? FromIntersect4(type3.allOf) : IsObject3(type3) ? FromObject9(type3.properties) : IsTuple(type3) ? FromTuple4(type3.items) : IsUnion(type3) ? FromUnion7(type3.anyOf) : type3;
}

// typebox/build/type/engine/readonly_object/instantiate.mjs
function ReadonlyObjectAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType17(type3), {}, options) : ReadonlyObjectDeferred(type3);
  return result;
}
function ReadonlyObjectInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return ReadonlyObjectAction(instantiatedType, options);
}

// typebox/build/type/engine/ref/instantiate.mjs
function RefInstantiate(context, state2, type3, ref4) {
  return state2.visited.includes(ref4) ? type3 : (ref4 in context) ? InstantiateType(context, State(state2["callstack"], [...state2["visited"], ref4]), context[ref4]) : type3;
}

// typebox/build/type/engine/required/from_cyclic.mjs
function FromCyclic5(defs2, ref4) {
  const target2 = CyclicTarget(defs2, ref4);
  const partial = FromType18(target2);
  const result = Cyclic(exports_memory.Assign(defs2, { [ref4]: partial }), ref4);
  return result;
}

// typebox/build/type/engine/required/from_dependent.mjs
function FromDependent5(if_, then_, else_) {
  const evaluated = EvaluateDependent(if_, then_, else_);
  const result = FromType18(evaluated);
  return result;
}

// typebox/build/type/engine/required/from_intersect.mjs
function FromIntersect5(types2) {
  const evaluated = EvaluateIntersect(types2);
  const result = FromType18(evaluated);
  return result;
}

// typebox/build/type/engine/required/from_union.mjs
function FromUnion8(types2) {
  const result = types2.map((type3) => FromType18(type3));
  return Union(result);
}

// typebox/build/type/engine/required/from_object.mjs
function FromObject10(properties4) {
  const mapped = exports_guard.Keys(properties4).reduce((result2, left) => {
    return { ...result2, [left]: RemoveOptional(properties4[left]) };
  }, {});
  const result = _Object_(mapped);
  return result;
}

// typebox/build/type/engine/required/from_type.mjs
function FromType18(type3) {
  return IsCyclic(type3) ? FromCyclic5(type3.$defs, type3.$ref) : IsDependent(type3) ? FromDependent5(type3.if, type3.then, type3.else) : IsIntersect(type3) ? FromIntersect5(type3.allOf) : IsUnion(type3) ? FromUnion8(type3.anyOf) : IsObject3(type3) ? FromObject10(type3.properties) : _Object_({});
}

// typebox/build/type/action/required.mjs
function RequiredDeferred(type3, options = {}) {
  return Deferred("Required", [type3], options);
}

// typebox/build/type/engine/required/instantiate.mjs
function RequiredAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(FromType18(type3), {}, options) : RequiredDeferred(type3, options);
  return result;
}
function RequiredInstantiate(context, state2, type3, options) {
  const instaniatedType = InstantiateType(context, state2, type3);
  return RequiredAction(instaniatedType, options);
}

// typebox/build/type/action/return_type.mjs
function ReturnTypeDeferred(type3, options = {}) {
  return Deferred("ReturnType", [type3], options);
}

// typebox/build/type/engine/return_type/instantiate.mjs
function ReturnTypeOperation(type3) {
  return IsFunction3(type3) ? type3["returnType"] : Never();
}
function ReturnTypeAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(ReturnTypeOperation(type3), {}, options) : ReturnTypeDeferred(type3, options);
  return result;
}
function ReturnTypeInstantiate(context, state2, type3, options = {}) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return ReturnTypeAction(instantiatedType, options);
}

// typebox/build/type/action/with.mjs
function WithDeferred(type3, options) {
  return Deferred("With", [type3, options], {});
}
function With(type3, options) {
  return WithAction(type3, options);
}

// typebox/build/type/engine/with/instantiate.mjs
function WithAction(type3, options) {
  const result = CanInstantiate([type3]) ? exports_memory.Update(type3, {}, options) : WithDeferred(type3, options);
  return result;
}
function WithInstantiate(context, state2, type3, options) {
  const instaniatedType = InstantiateType(context, state2, type3);
  return WithAction(instaniatedType, options);
}

// typebox/build/type/engine/rest/spread.mjs
function SpreadElement(type3) {
  const result = IsRest(type3) ? IsTuple(type3.items) ? RestSpread(type3.items.items) : IsInfer(type3.items) ? [type3] : IsRef2(type3.items) ? [type3] : [Never()] : [type3];
  return result;
}
function RestSpread(types2) {
  const result = types2.reduce((result2, left) => {
    return [...result2, ...SpreadElement(left)];
  }, []);
  return result;
}
// typebox/build/type/engine/instantiate.mjs
function State(callstack, visited) {
  return { callstack, visited };
}
function CanInstantiate(types2) {
  return exports_guard.ShiftLeft(types2, (left, right) => IsRef2(left) ? false : CanInstantiate(right), () => true);
}
function InstantiateProperties(context, state2, properties4) {
  return exports_guard.Keys(properties4).reduce((result, key) => {
    return { ...result, [key]: InstantiateType(context, state2, properties4[key]) };
  }, {});
}
function InstantiateElements(context, state2, types2) {
  const elements = InstantiateTypes(context, state2, types2);
  const result = RestSpread(elements);
  return result;
}
function InstantiateTypes(context, state2, types2) {
  return types2.map((type3) => InstantiateType(context, state2, type3));
}
function WithModifiers(type3, instantiatedType) {
  const withOptional = IsOptional(type3) ? AddOptionalAction(instantiatedType, {}) : instantiatedType;
  const withReadonly = IsReadonly(type3) ? AddReadonlyAction(withOptional, {}) : withOptional;
  const withImmutable = IsImmutable(type3) ? AddImmutableAction(withReadonly, {}) : withReadonly;
  return withImmutable;
}
function InstantiateDeferred(context, state2, action, parameters, options) {
  return exports_guard.IsEqual(action, "AddImmutable") ? AddImmutableInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "RemoveImmutable") ? RemoveImmutableInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "AddReadonly") ? AddReadonlyInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "RemoveReadonly") ? RemoveReadonlyInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "AddOptional") ? AddOptionalInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "RemoveOptional") ? RemoveOptionalInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Capitalize") ? CapitalizeInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Conditional") ? ConditionalInstantiate(context, state2, parameters[0], parameters[1], parameters[2], parameters[3], options) : exports_guard.IsEqual(action, "ConstructorParameters") ? ConstructorParametersInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Evaluate") ? EvaluateInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Exclude") ? ExcludeInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "Extract") ? ExtractInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "Index") ? IndexInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "InstanceType") ? InstanceTypeInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Interface") ? InterfaceInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "KeyOf") ? KeyOfInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Lowercase") ? LowercaseInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Mapped") ? MappedInstantiate(context, state2, parameters[0], parameters[1], parameters[2], parameters[3], options) : exports_guard.IsEqual(action, "Module") ? ModuleInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "NonNullable") ? NonNullableInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Pick") ? PickInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "Parameters") ? ParametersInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Partial") ? PartialInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Omit") ? OmitInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "ReadonlyObject") ? ReadonlyObjectInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Record") ? RecordInstantiate(context, state2, parameters[0], parameters[1], options) : exports_guard.IsEqual(action, "Required") ? RequiredInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "ReturnType") ? ReturnTypeInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "TemplateLiteral") ? TemplateLiteralInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Uncapitalize") ? UncapitalizeInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "Uppercase") ? UppercaseInstantiate(context, state2, parameters[0], options) : exports_guard.IsEqual(action, "With") ? WithInstantiate(context, state2, parameters[0], parameters[1]) : Deferred(action, parameters, options);
}
function InstantiateImmediate(context, state2, type3) {
  const instantiatedType = IsRef2(type3) ? RefInstantiate(context, state2, type3, type3.$ref) : IsArray3(type3) ? _Array_(InstantiateType(context, state2, type3.items), ArrayOptions(type3)) : IsCall(type3) ? CallInstantiate(context, state2, type3.target, type3.arguments) : IsConstructor3(type3) ? Constructor(InstantiateTypes(context, state2, type3.parameters), InstantiateType(context, state2, type3.instanceType), ConstructorOptions(type3)) : IsFunction3(type3) ? _Function_(InstantiateTypes(context, state2, type3.parameters), InstantiateType(context, state2, type3.returnType), FunctionOptions(type3)) : IsDependent(type3) ? Dependent(InstantiateType(context, state2, type3.if), InstantiateType(context, state2, type3.then), InstantiateType(context, state2, type3.else), DependentOptions(type3)) : IsIntersect(type3) ? Intersect(InstantiateTypes(context, state2, type3.allOf), IntersectOptions(type3)) : IsObject3(type3) ? _Object_(InstantiateProperties(context, state2, type3.properties), ObjectOptions(type3)) : IsRecord(type3) ? RecordFromPattern(RecordPattern(type3), InstantiateType(context, state2, RecordValue(type3))) : IsRest(type3) ? Rest(InstantiateType(context, state2, type3.items)) : IsTuple(type3) ? Tuple(InstantiateElements(context, state2, type3.items), TupleOptions(type3)) : IsUnion(type3) ? Union(InstantiateTypes(context, state2, type3.anyOf), UnionOptions(type3)) : type3;
  const withModifiers = WithModifiers(type3, instantiatedType);
  return withModifiers;
}
function InstantiateType(context, state2, type3) {
  const result = IsDeferred(type3) ? InstantiateDeferred(context, state2, type3.action, type3.parameters, type3.options) : InstantiateImmediate(context, state2, type3);
  return result;
}
function Instantiate(context, type3) {
  return InstantiateType(context, State([], []), type3);
}

// typebox/build/type/engine/immutable/instantiate_add.mjs
function AddImmutableOperation(type3) {
  return exports_memory.Update(type3, { "~immutable": true }, {});
}
function AddImmutableAction(type3, options) {
  const result = exports_memory.Update(AddImmutableOperation(type3), {}, options);
  return result;
}
function AddImmutableInstantiate(context, state2, type3, options) {
  const instantiatedType = InstantiateType(context, state2, type3);
  return AddImmutableAction(instantiatedType, options);
}

// typebox/build/type/action/_add_immutable.mjs
function AddImmutable(type3, options = {}) {
  return AddImmutableAction(type3, options);
}
// typebox/build/type/action/evaluate.mjs
function Evaluate2(type3, options = {}) {
  return EvaluateAction(type3, options);
}
// typebox/build/type/engine/priority/priority.mjs
function Comparer(left, right) {
  const compareResult = Compare(left, right);
  return exports_guard.IsEqual(compareResult, CompareResultRightInside) ? 1 : exports_guard.IsEqual(compareResult, CompareResultDisjoint) ? 1 : 0;
}
function Insert(type3, types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => exports_guard.IsEqual(Comparer(type3, left), 1) ? Insert(type3, right, [...result, left]) : [...result, type3, ...types2], () => [...result, type3]);
}
function Sort(types2, result = []) {
  return exports_guard.ShiftLeft(types2, (left, right) => Sort(right, Insert(left, result)), () => result);
}
function Priority(types2) {
  const result = Sort(types2);
  return result;
}
// typebox/build/value/clean/from_array.mjs
function FromArray7(context, type3, value) {
  if (!exports_guard.IsArray(value))
    return value;
  return value.map((value2) => FromType19(context, type3.items, value2));
}

// typebox/build/value/clean/from_cyclic.mjs
function FromCyclic6(context, type3, value) {
  return FromType19({ ...context, ...type3.$defs }, Ref2(type3.$ref), value);
}

// typebox/build/value/clean/from_intersect.mjs
function EvaluateIntersection(context, type3) {
  const additionalProperties3 = exports_guard.HasPropertyKey(type3, "unevaluatedProperties") ? { additionalProperties: type3.unevaluatedProperties } : {};
  const instantiated = Instantiate(context, type3);
  const evaluated = Evaluate2(instantiated);
  return IsObject3(evaluated) ? With(evaluated, additionalProperties3) : evaluated;
}
function FromIntersect6(context, type3, value) {
  const evaluated = EvaluateIntersection(context, type3);
  return FromType19(context, evaluated, value);
}

// typebox/build/value/clean/additional.mjs
function GetAdditionalProperties(type3) {
  const additionalProperties3 = exports_guard.HasPropertyKey(type3, "additionalProperties") ? type3.additionalProperties : undefined;
  return additionalProperties3;
}

// typebox/build/value/clean/from_object.mjs
function FromObject11(context, type3, value) {
  if (!exports_guard.IsObject(value) || exports_guard.IsArray(value))
    return value;
  const additionalProperties3 = GetAdditionalProperties(type3);
  for (const key of exports_guard.Keys(value)) {
    if (exports_guard.HasPropertyKey(type3.properties, key)) {
      value[key] = FromType19(context, type3.properties[key], value[key]);
      continue;
    }
    const unknownCheck = exports_guard.IsBoolean(additionalProperties3) && exports_guard.IsEqual(additionalProperties3, true) || IsSchema2(additionalProperties3) && Check2(context, additionalProperties3, value[key]);
    if (unknownCheck) {
      value[key] = FromType19(context, additionalProperties3, value[key]);
      continue;
    }
    delete value[key];
  }
  return value;
}

// typebox/build/value/clean/from_record.mjs
function FromRecord3(context, type3, value) {
  if (!exports_guard.IsObject(value))
    return value;
  const additionalProperties3 = GetAdditionalProperties(type3);
  const [recordPattern, recordValue] = [new RegExp(RecordPattern(type3)), RecordValue(type3)];
  for (const key of exports_guard.Keys(value)) {
    if (recordPattern.test(key)) {
      value[key] = FromType19(context, recordValue, value[key]);
      continue;
    }
    const unknownCheck = exports_guard.IsBoolean(additionalProperties3) && exports_guard.IsEqual(additionalProperties3, true) || IsSchema2(additionalProperties3) && Check2(context, additionalProperties3, value[key]);
    if (unknownCheck) {
      value[key] = FromType19(context, additionalProperties3, value[key]);
      continue;
    }
    delete value[key];
  }
  return value;
}

// typebox/build/value/clean/from_ref.mjs
function FromRef5(context, type3, value) {
  return exports_guard.HasPropertyKey(context, type3.$ref) ? FromType19(context, context[type3.$ref], value) : value;
}

// typebox/build/value/clean/from_tuple.mjs
function FromTuple5(context, schema5, value) {
  if (!exports_guard.IsArray(value))
    return value;
  const length = Math.min(value.length, schema5.items.length);
  for (let index3 = 0;index3 < length; index3++) {
    value[index3] = FromType19(context, schema5.items[index3], value[index3]);
  }
  return exports_guard.IsGreaterThan(value.length, length) ? value.slice(0, length) : value;
}

// typebox/build/value/clone/clone.mjs
function Clone2(value) {
  return Clone(value);
}
// typebox/build/value/clean/from_union.mjs
function FromUnion9(context, type3, value) {
  for (const schema5 of type3.anyOf) {
    const clean = FromType19(context, schema5, Clone2(value));
    if (Check2(context, schema5, clean))
      return clean;
  }
  return value;
}

// typebox/build/value/clean/from_type.mjs
function FromType19(context, type3, value) {
  return IsArray3(type3) ? FromArray7(context, type3, value) : IsCyclic(type3) ? FromCyclic6(context, type3, value) : IsIntersect(type3) ? FromIntersect6(context, type3, value) : IsObject3(type3) ? FromObject11(context, type3, value) : IsRecord(type3) ? FromRecord3(context, type3, value) : IsRef2(type3) ? FromRef5(context, type3, value) : IsTuple(type3) ? FromTuple5(context, type3, value) : IsUnion(type3) ? FromUnion9(context, type3, value) : value;
}

// typebox/build/value/shared/union_priority_sort.mjs
function Modifiers(type3, next) {
  for (const key of guard_default.Keys(type3)) {
    if (guard_default.HasPropertyKey(next, key))
      continue;
    next[key] = type3[key];
  }
  return next;
}
function FromProperties4(properties4) {
  const result = {};
  for (const key of guard_default.Keys(properties4))
    result[key] = FromType20(properties4[key]);
  return result;
}
function FromPriorityTypes(types3) {
  return FromTypes6(Priority(types3));
}
function FromTypes6(types3) {
  return types3.map((type3) => FromType20(type3));
}
function FromType20(type3) {
  const next = IsArray3(type3) ? _Array_(FromType20(type3.items), ArrayOptions(type3)) : IsIntersect(type3) ? Intersect(FromTypes6(type3.allOf)) : IsUnion(type3) ? Union(FromPriorityTypes(type3.anyOf)) : IsObject3(type3) ? _Object_(FromProperties4(type3.properties)) : IsRecord(type3) ? Record(RecordKey(type3), FromType20(RecordValue(type3))) : IsTuple(type3) ? Tuple(FromTypes6(type3.items)) : type3;
  return Modifiers(type3, next);
}
function UnionPrioritySort(type3) {
  const result = FromType20(type3);
  return result;
}

// typebox/build/value/clean/clean.mjs
function Clean(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  const sorted = exports_settings.Get().unionPrioritySort ? UnionPrioritySort(type3) : type3;
  return FromType19(context, sorted, value);
}
// typebox/build/value/convert/try/try.mjs
var exports_try = {};
__export(exports_try, {
  TryUndefined: () => TryUndefined,
  TryString: () => TryString,
  TryNumber: () => TryNumber,
  TryNull: () => TryNull,
  TryBoolean: () => TryBoolean,
  TryBigInt: () => TryBigInt,
  TryArray: () => TryArray,
  Ok: () => Ok,
  IsOk: () => IsOk,
  Fail: () => Fail
});

// typebox/build/value/convert/try/try_result.mjs
function IsOk(value) {
  return exports_guard.IsObject(value) && exports_guard.HasPropertyKey(value, "value");
}
function Ok(value) {
  return { value };
}
function Fail() {
  return;
}

// typebox/build/value/convert/try/try_array.mjs
function TryArray(value) {
  return exports_guard.IsArray(value) ? Ok(value) : Ok([value]);
}
// typebox/build/value/convert/try/try_bigint.mjs
function FromBoolean2(value) {
  return exports_guard.IsEqual(value, true) ? Ok(BigInt(1)) : Ok(BigInt(0));
}
var bigintPattern = /^-?(0|[1-9]\d*)n$/;
var decimalPattern = /^-?(0|[1-9]\d*)\.\d+$/;
var integerPattern = /^-?(0|[1-9]\d*)$/;
function IsStringBigIntLike(value) {
  return bigintPattern.test(value);
}
function IsStringDecimalLike(value) {
  return decimalPattern.test(value);
}
function IsStringIntegerLike(value) {
  return integerPattern.test(value);
}
function FromString2(value) {
  const lowercase2 = value.toLowerCase();
  return IsStringBigIntLike(value) ? Ok(BigInt(value.slice(0, value.length - 1))) : IsStringDecimalLike(value) ? Ok(BigInt(value.split(".")[0])) : IsStringIntegerLike(value) ? Ok(BigInt(value)) : exports_guard.IsEqual(lowercase2, "false") ? Ok(BigInt(0)) : exports_guard.IsEqual(lowercase2, "true") ? Ok(BigInt(1)) : Fail();
}
function TryBigInt(value) {
  return exports_guard.IsBigInt(value) ? Ok(value) : exports_guard.IsBoolean(value) ? FromBoolean2(value) : exports_guard.IsNumber(value) ? Ok(BigInt(Math.trunc(value))) : exports_guard.IsNull(value) ? Ok(BigInt(0)) : exports_guard.IsString(value) ? FromString2(value) : exports_guard.IsUndefined(value) ? Ok(BigInt(0)) : Fail();
}
// typebox/build/value/convert/try/try_boolean.mjs
function FromBigInt2(value) {
  return exports_guard.IsEqual(value, BigInt(0)) ? Ok(false) : exports_guard.IsEqual(value, BigInt(1)) ? Ok(true) : Fail();
}
function FromNumber2(value) {
  return exports_guard.IsEqual(value, 0) ? Ok(false) : exports_guard.IsEqual(value, 1) ? Ok(true) : Fail();
}
function FromString3(value) {
  return exports_guard.IsEqual(value.toLowerCase(), "false") ? Ok(false) : exports_guard.IsEqual(value.toLowerCase(), "true") ? Ok(true) : exports_guard.IsEqual(value, "0") ? Ok(false) : exports_guard.IsEqual(value, "1") ? Ok(true) : Fail();
}
function TryBoolean(value) {
  return exports_guard.IsBigInt(value) ? FromBigInt2(value) : exports_guard.IsBoolean(value) ? Ok(value) : exports_guard.IsNumber(value) ? FromNumber2(value) : exports_guard.IsNull(value) ? Ok(false) : exports_guard.IsString(value) ? FromString3(value) : exports_guard.IsUndefined(value) ? Ok(false) : Fail();
}
// typebox/build/value/convert/try/try_null.mjs
function FromBigInt3(value) {
  return exports_guard.IsEqual(value, BigInt(0)) ? Ok(null) : Fail();
}
function FromBoolean3(value) {
  return exports_guard.IsEqual(value, false) ? Ok(null) : Fail();
}
function FromNumber3(value) {
  return exports_guard.IsEqual(value, 0) ? Ok(null) : Fail();
}
function FromString4(value) {
  const lowercase2 = value.toLowerCase();
  const predicate = exports_guard.IsEqual(lowercase2, "undefined") || exports_guard.IsEqual(lowercase2, "null") || exports_guard.IsEqual(value, "") || exports_guard.IsEqual(value, "0");
  return predicate ? Ok(null) : Fail();
}
function TryNull(value) {
  return exports_guard.IsBigInt(value) ? FromBigInt3(value) : exports_guard.IsBoolean(value) ? FromBoolean3(value) : exports_guard.IsNumber(value) ? FromNumber3(value) : exports_guard.IsNull(value) ? Ok(null) : exports_guard.IsString(value) ? FromString4(value) : exports_guard.IsUndefined(value) ? Ok(null) : Fail();
}
// typebox/build/value/convert/try/try_number.mjs
var maxBigInt = BigInt(Number.MAX_SAFE_INTEGER);
var minBigInt = BigInt(Number.MIN_SAFE_INTEGER);
function FromBigInt4(value) {
  return value <= maxBigInt && value >= minBigInt ? Ok(Number(value)) : Fail();
}
function FromBoolean4(value) {
  return Ok(value ? 1 : 0);
}
function FromString5(value) {
  const coerced = +value;
  if (exports_guard.IsNumber(coerced))
    return Ok(coerced);
  const lowercase2 = value.toLowerCase();
  if (exports_guard.IsEqual(lowercase2, "false"))
    return Ok(0);
  if (exports_guard.IsEqual(lowercase2, "true"))
    return Ok(1);
  const result = TryBigInt(value);
  if (IsOk(result))
    return result.value <= maxBigInt && result.value >= minBigInt ? Ok(Number(result.value)) : Fail();
  return Fail();
}
function TryNumber(value) {
  return exports_guard.IsBigInt(value) ? FromBigInt4(value) : exports_guard.IsBoolean(value) ? FromBoolean4(value) : exports_guard.IsNumber(value) ? Ok(value) : exports_guard.IsNull(value) ? Ok(0) : exports_guard.IsString(value) ? FromString5(value) : exports_guard.IsUndefined(value) ? Ok(0) : Fail();
}
// typebox/build/value/convert/try/try_string.mjs
function TryString(value) {
  return exports_guard.IsBigInt(value) ? Ok(value.toString()) : exports_guard.IsBoolean(value) ? Ok(value.toString()) : exports_guard.IsNumber(value) ? Ok(value.toString()) : exports_guard.IsNull(value) ? Ok("null") : exports_guard.IsString(value) ? Ok(value) : exports_guard.IsUndefined(value) ? Ok("") : Fail();
}
// typebox/build/value/convert/try/try_undefined.mjs
function FromBigInt5(value) {
  return exports_guard.IsEqual(value, BigInt(0)) ? Ok(undefined) : Fail();
}
function FromBoolean5(value) {
  return exports_guard.IsEqual(value, false) ? Ok(undefined) : Fail();
}
function FromNumber4(value) {
  return exports_guard.IsEqual(value, 0) ? Ok(undefined) : Fail();
}
function FromString6(value) {
  const lowercase2 = value.toLowerCase();
  const predicate = exports_guard.IsEqual(lowercase2, "undefined") || exports_guard.IsEqual(lowercase2, "null") || exports_guard.IsEqual(value, "") || exports_guard.IsEqual(value, "0");
  return predicate ? Ok(undefined) : Fail();
}
function TryUndefined(value) {
  return exports_guard.IsBigInt(value) ? FromBigInt5(value) : exports_guard.IsBoolean(value) ? FromBoolean5(value) : exports_guard.IsNumber(value) ? FromNumber4(value) : exports_guard.IsNull(value) ? Ok(undefined) : exports_guard.IsString(value) ? FromString6(value) : exports_guard.IsUndefined(value) ? Ok(value) : Fail();
}
// typebox/build/value/convert/from_array.mjs
function FromArray8(context, type3, value) {
  const result = exports_try.TryArray(value);
  return result.value.map((value2) => FromType21(context, type3.items, value2));
}

// typebox/build/value/convert/from_bigint.mjs
function FromBigInt6(_context2, _type, value) {
  const result = exports_try.TryBigInt(value);
  return exports_try.IsOk(result) ? result.value : value;
}

// typebox/build/value/convert/from_boolean.mjs
function FromBoolean6(_context2, _type, value) {
  const result = exports_try.TryBoolean(value);
  return exports_try.IsOk(result) ? result.value : value;
}

// typebox/build/value/convert/from_cyclic.mjs
function FromCyclic7(context, type3, value) {
  return FromType21({ ...context, ...type3.$defs }, Ref2(type3.$ref), value);
}

// typebox/build/value/convert/from_enum.mjs
function FromEnum3(context, type3, value) {
  return FromType21(context, Evaluate2(type3), value);
}

// typebox/build/value/convert/from_integer.mjs
function FromInteger(_context2, _type, value) {
  const result = exports_try.TryNumber(value);
  return exports_try.IsOk(result) ? Math.trunc(result.value) : value;
}

// typebox/build/value/convert/from_intersect.mjs
function FromIntersect7(context, type3, value) {
  const instantiated = Instantiate(context, type3);
  const evaluated = Evaluate2(instantiated);
  return FromType21(context, evaluated, value);
}

// typebox/build/value/convert/from_literal.mjs
function FromLiteralBigInt(_context2, type3, value) {
  const result = exports_try.TryBigInt(value);
  return exports_try.IsOk(result) && exports_guard.IsEqual(type3.const, result.value) ? result.value : value;
}
function FromLiteralBoolean(_context2, type3, value) {
  const result = exports_try.TryBoolean(value);
  return exports_try.IsOk(result) && exports_guard.IsEqual(type3.const, result.value) ? result.value : value;
}
function FromLiteralNumber(_context2, type3, value) {
  const result = exports_try.TryNumber(value);
  return exports_try.IsOk(result) && exports_guard.IsEqual(type3.const, result.value) ? result.value : value;
}
function FromLiteralString(_context2, type3, value) {
  const result = exports_try.TryString(value);
  return exports_try.IsOk(result) && exports_guard.IsEqual(type3.const, result.value) ? result.value : value;
}
function FromLiteral6(context, type3, value) {
  if (exports_guard.IsEqual(type3.const, value))
    return value;
  return IsLiteralBigInt(type3) ? FromLiteralBigInt(context, type3, value) : IsLiteralBoolean(type3) ? FromLiteralBoolean(context, type3, value) : IsLiteralNumber(type3) ? FromLiteralNumber(context, type3, value) : IsLiteralString(type3) ? FromLiteralString(context, type3, value) : Unreachable();
}

// typebox/build/value/convert/from_null.mjs
function FromNull2(_context2, _type, value) {
  const result = exports_try.TryNull(value);
  return exports_try.IsOk(result) ? result.value : value;
}

// typebox/build/value/convert/from_number.mjs
function FromNumber5(_context2, _type, value) {
  const result = exports_try.TryNumber(value);
  return exports_try.IsOk(result) ? result.value : value;
}

// typebox/build/value/convert/from_additional.mjs
function FromAdditionalProperties(context, entries, additionalProperties3, value) {
  const keys2 = exports_guard.Keys(value);
  for (const [regexp, _] of entries) {
    for (const key of keys2) {
      if (!regexp.test(key)) {
        value[key] = FromType21(context, additionalProperties3, value[key]);
      }
    }
  }
  return value;
}

// typebox/build/value/shared/optional_undefined.mjs
function IsOptionalUndefined(property, key, value) {
  return IsOptional(property) && exports_guard.IsUndefined(value[key]);
}

// typebox/build/value/convert/from_object.mjs
function FromProperties5(context, type3, value) {
  const entries = exports_guard.EntriesRegExp(type3.properties);
  const keys2 = exports_guard.Keys(value);
  for (const [regexp, property] of entries) {
    for (const key of keys2) {
      if (!regexp.test(key) || IsOptionalUndefined(property, key, value))
        continue;
      value[key] = FromType21(context, property, value[key]);
    }
  }
  return exports_guard.HasPropertyKey(type3, "additionalProperties") && exports_guard.IsObject(type3.additionalProperties) ? FromAdditionalProperties(context, entries, type3.additionalProperties, value) : value;
}
function FromObject12(context, type3, value) {
  return exports_guard.IsObjectNotArray(value) ? FromProperties5(context, type3, value) : value;
}

// typebox/build/value/convert/from_record.mjs
function FromPatternProperties(context, type3, value) {
  const entries = exports_guard.EntriesRegExp(type3.patternProperties);
  const keys2 = exports_guard.Keys(value);
  for (const [regexp, schema5] of entries) {
    for (const key of keys2) {
      if (regexp.test(key)) {
        value[key] = FromType21(context, schema5, value[key]);
      }
    }
  }
  return exports_guard.HasPropertyKey(type3, "additionalProperties") && exports_guard.IsObject(type3.additionalProperties) ? FromAdditionalProperties(context, entries, type3.additionalProperties, value) : value;
}
function FromRecord4(context, type3, value) {
  return exports_guard.IsObjectNotArray(value) ? FromPatternProperties(context, type3, value) : value;
}

// typebox/build/value/convert/from_ref.mjs
function FromRef6(context, type3, value) {
  return exports_guard.HasPropertyKey(context, type3.$ref) ? FromType21(context, context[type3.$ref], value) : value;
}

// typebox/build/value/convert/from_string.mjs
function FromString7(_context2, _type, value) {
  const result = exports_try.TryString(value);
  return exports_try.IsOk(result) ? result.value : value;
}

// typebox/build/value/convert/from_template_literal.mjs
function FromTemplateLiteral4(context, type3, value) {
  return FromType21(context, Evaluate2(type3), value);
}

// typebox/build/value/convert/from_tuple.mjs
function FromTuple6(context, type3, value) {
  if (!exports_guard.IsArray(value))
    return value;
  for (let index3 = 0;index3 < Math.min(type3.items.length, value.length); index3++) {
    value[index3] = FromType21(context, type3.items[index3], value[index3]);
  }
  return value;
}

// typebox/build/value/convert/from_undefined.mjs
function FromUndefined2(_context2, _type, value) {
  const result = exports_try.TryUndefined(value);
  return exports_try.IsOk(result) ? result.value : value;
}

// typebox/build/value/convert/from_union.mjs
function FromUnion10(context, type3, value) {
  const matched = type3.anyOf.some((type4) => Check2(context, type4, value));
  if (matched)
    return value;
  const candidates2 = type3.anyOf.map((type4) => FromType21(context, type4, Clone2(value)));
  const selected = candidates2.find((value2) => Check2(context, type3, value2));
  return exports_guard.IsUndefined(selected) ? value : selected;
}

// typebox/build/value/convert/from_void.mjs
function FromVoid(_context2, _type, value) {
  const result = exports_try.TryUndefined(value);
  return exports_try.IsOk(result) ? undefined : value;
}

// typebox/build/value/convert/from_type.mjs
function FromType21(context, type3, value) {
  return IsArray3(type3) ? FromArray8(context, type3, value) : IsBigInt3(type3) ? FromBigInt6(context, type3, value) : IsBoolean4(type3) ? FromBoolean6(context, type3, value) : IsCyclic(type3) ? FromCyclic7(context, type3, value) : IsEnum2(type3) ? FromEnum3(context, type3, value) : IsInteger3(type3) ? FromInteger(context, type3, value) : IsIntersect(type3) ? FromIntersect7(context, type3, value) : IsLiteral(type3) ? FromLiteral6(context, type3, value) : IsNull3(type3) ? FromNull2(context, type3, value) : IsNumber4(type3) ? FromNumber5(context, type3, value) : IsObject3(type3) ? FromObject12(context, type3, value) : IsRecord(type3) ? FromRecord4(context, type3, value) : IsRef2(type3) ? FromRef6(context, type3, value) : IsString4(type3) ? FromString7(context, type3, value) : IsTemplateLiteral(type3) ? FromTemplateLiteral4(context, type3, value) : IsTuple(type3) ? FromTuple6(context, type3, value) : IsUndefined3(type3) ? FromUndefined2(context, type3, value) : IsUnion(type3) ? FromUnion10(context, type3, value) : IsVoid(type3) ? FromVoid(context, type3, value) : value;
}

// typebox/build/value/convert/convert.mjs
function Convert(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  return FromType21(context, type3, value);
}
// typebox/build/value/default/from_array.mjs
function FromArray9(context, type3, value) {
  if (!exports_guard.IsArray(value))
    return value;
  for (let i = 0;i < value.length; i++) {
    value[i] = FromType22(context, type3.items, value[i]);
  }
  return value;
}

// typebox/build/value/default/from_cyclic.mjs
function FromCyclic8(context, type3, value) {
  return FromType22({ ...context, ...type3.$defs }, Ref2(type3.$ref), value);
}

// typebox/build/value/default/from_default.mjs
function FromDefault(type3, value) {
  if (!exports_guard.IsUndefined(value))
    return value;
  return exports_guard.IsFunction(type3.default) ? type3.default() : Clone2(type3.default);
}

// typebox/build/value/default/from_intersect.mjs
function FromIntersect8(context, type3, value) {
  const instantiated = Instantiate(context, type3);
  const evaluated = Evaluate2(instantiated);
  return FromType22(context, evaluated, value);
}

// typebox/build/value/default/from_object.mjs
function FromObject13(context, type3, value) {
  if (!exports_guard.IsObject(value))
    return value;
  const knownPropertyKeys = exports_guard.Keys(type3.properties);
  for (const key of knownPropertyKeys) {
    const propertyValue = FromType22(context, type3.properties[key], value[key]);
    const isUnassignableUndefined = exports_guard.IsUndefined(propertyValue) && (IsOptional(type3.properties[key]) || !exports_guard.HasPropertyKey(type3.properties[key], "default"));
    if (isUnassignableUndefined)
      continue;
    value[key] = propertyValue;
  }
  if (!IsAdditionalProperties(type3) || exports_guard.IsBoolean(type3.additionalProperties))
    return value;
  for (const key of exports_guard.Keys(value)) {
    if (knownPropertyKeys.includes(key))
      continue;
    value[key] = FromType22(context, type3.additionalProperties, value[key]);
  }
  return value;
}

// typebox/build/value/default/from_record.mjs
function FromRecord5(context, type3, value) {
  if (!exports_guard.IsObject(value))
    return value;
  const [recordKey, recordValue] = [new RegExp(RecordPattern(type3)), RecordValue(type3)];
  for (const key of exports_guard.Keys(value)) {
    if (!(recordKey.test(key) && IsDefault(recordValue)))
      continue;
    value[key] = FromType22(context, recordValue, value[key]);
  }
  if (!IsAdditionalProperties(type3))
    return value;
  for (const key of exports_guard.Keys(value)) {
    if (recordKey.test(key))
      continue;
    value[key] = FromType22(context, type3.additionalProperties, value[key]);
  }
  return value;
}

// typebox/build/value/default/from_ref.mjs
function FromRef7(context, type3, value) {
  return exports_guard.HasPropertyKey(context, type3.$ref) ? FromType22(context, context[type3.$ref], value) : value;
}

// typebox/build/value/default/from_tuple.mjs
function FromTuple7(context, schema5, value) {
  if (!exports_guard.IsArray(value))
    return value;
  const [items3, max] = [schema5.items, Math.max(schema5.items.length, value.length)];
  for (let i = 0;i < max; i++) {
    if (i < items3.length)
      value[i] = FromType22(context, items3[i], value[i]);
  }
  return value;
}

// typebox/build/value/default/from_union.mjs
function FromUnion11(context, schema5, value) {
  for (const inner of schema5.anyOf) {
    const result = FromType22(context, inner, Clone2(value));
    if (Check2(context, inner, result)) {
      return result;
    }
  }
  return value;
}

// typebox/build/value/default/from_type.mjs
function FromType22(context, type3, value) {
  const defaulted = IsDefault(type3) ? FromDefault(type3, value) : value;
  return IsArray3(type3) ? FromArray9(context, type3, defaulted) : IsCyclic(type3) ? FromCyclic8(context, type3, defaulted) : IsIntersect(type3) ? FromIntersect8(context, type3, defaulted) : IsObject3(type3) ? FromObject13(context, type3, defaulted) : IsRecord(type3) ? FromRecord5(context, type3, defaulted) : IsRef2(type3) ? FromRef7(context, type3, defaulted) : IsTuple(type3) ? FromTuple7(context, type3, defaulted) : IsUnion(type3) ? FromUnion11(context, type3, defaulted) : defaulted;
}

// typebox/build/value/default/default.mjs
function Default(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  return FromType22(context, type3, value);
}
// typebox/build/value/pipeline/pipeline.mjs
function Pipeline(pipeline) {
  return (...args) => {
    const [context, type3, value] = exports_arguments.Match(args, {
      3: (context2, type4, value2) => [context2, type4, value2],
      2: (type4, value2) => [{}, type4, value2]
    });
    return pipeline.reduce((result, func) => func(context, type3, result), value);
  };
}
// typebox/build/value/codec/callback.mjs
function Decode2(_context2, type3, value) {
  return type3["~codec"].decode(value);
}
function Encode2(_context2, type3, value) {
  return type3["~codec"].encode(value);
}
function Callback(direction, context, type3, value) {
  if (!IsCodec(type3))
    return value;
  return exports_guard.IsEqual(direction, "Decode") ? Decode2(context, type3, value) : Encode2(context, type3, value);
}

// typebox/build/value/codec/from_array.mjs
function Decode3(direction, context, type3, value) {
  if (!exports_guard.IsArray(value))
    return value;
  for (let i = 0;i < value.length; i++) {
    value[i] = FromType23(direction, context, type3.items, value[i]);
  }
  return Callback(direction, context, type3, value);
}
function Encode3(direction, context, type3, value) {
  const exterior = Callback(direction, context, type3, value);
  if (!exports_guard.IsArray(exterior))
    return exterior;
  for (let i = 0;i < exterior.length; i++) {
    exterior[i] = FromType23(direction, context, type3.items, exterior[i]);
  }
  return exterior;
}
function FromArray10(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Decode3(direction, context, type3, value) : Encode3(direction, context, type3, value);
}

// typebox/build/value/codec/from_cyclic.mjs
function FromCyclic9(direction, context, type3, value) {
  value = FromType23(direction, { ...context, ...type3.$defs }, Ref2(type3.$ref), value);
  return Callback(direction, context, type3, value);
}

// typebox/build/value/codec/from_intersect.mjs
function MergeInteriors(interiors) {
  return interiors.reduce((results, interior) => ({ ...results, ...interior }), {});
}
function NonMatchingInterior(value, interiors) {
  for (const interior of interiors)
    if (!exports_guard.IsDeepEqual(value, interior))
      return interior;
  return value;
}
function Decode4(direction, context, type3, value) {
  if (exports_guard.IsEqual(type3.allOf.length, 0))
    return Callback(direction, context, type3, value);
  const interiors = type3.allOf.map((schema5) => FromType23(direction, context, schema5, Clean(schema5, Clone2(value))));
  const structural = interiors.every((result) => exports_guard.IsObject(result));
  const exterior = structural ? MergeInteriors(interiors) : NonMatchingInterior(value, interiors);
  return Callback(direction, context, type3, exterior);
}
function Encode4(direction, context, type3, value) {
  if (exports_guard.IsEqual(type3.allOf.length, 0))
    return Callback(direction, context, type3, value);
  const exterior = Callback(direction, context, type3, value);
  const interiors = type3.allOf.map((schema5) => FromType23(direction, context, schema5, Clean(schema5, Clone2(exterior))));
  const structural = interiors.every((result) => exports_guard.IsObject(result));
  if (structural)
    return MergeInteriors(interiors);
  return NonMatchingInterior(exterior, interiors);
}
function FromIntersect9(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Decode4(direction, context, type3, value) : Encode4(direction, context, type3, value);
}

// typebox/build/value/codec/from_object.mjs
function Decode5(direction, context, type3, value) {
  if (!exports_guard.IsObjectNotArray(value))
    return value;
  for (const key of exports_guard.Keys(type3.properties)) {
    if (!exports_guard.HasPropertyKey(value, key) || IsOptionalUndefined(type3.properties[key], key, value))
      continue;
    value[key] = FromType23(direction, context, type3.properties[key], value[key]);
  }
  return Callback(direction, context, type3, value);
}
function Encode5(direction, context, type3, value) {
  const exterior = Callback(direction, context, type3, value);
  if (!exports_guard.IsObjectNotArray(exterior))
    return exterior;
  for (const key of exports_guard.Keys(type3.properties)) {
    if (!exports_guard.HasPropertyKey(exterior, key) || IsOptionalUndefined(type3.properties[key], key, exterior))
      continue;
    exterior[key] = FromType23(direction, context, type3.properties[key], exterior[key]);
  }
  return exterior;
}
function FromObject14(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Decode5(direction, context, type3, value) : Encode5(direction, context, type3, value);
}

// typebox/build/value/codec/from_record.mjs
function Decode6(direction, context, type3, value) {
  if (!exports_guard.IsObjectNotArray(value))
    return value;
  const regexp = new RegExp(RecordPattern(type3));
  for (const key of exports_guard.Keys(value)) {
    if (!regexp.test(key))
      continue;
    value[key] = FromType23(direction, context, RecordValue(type3), value[key]);
  }
  return Callback(direction, context, type3, value);
}
function Encode6(direction, context, type3, value) {
  const exterior = Callback(direction, context, type3, value);
  if (!exports_guard.IsObjectNotArray(exterior))
    return exterior;
  const regexp = new RegExp(RecordPattern(type3));
  for (const key of exports_guard.Keys(exterior)) {
    if (!regexp.test(key))
      continue;
    exterior[key] = FromType23(direction, context, RecordValue(type3), exterior[key]);
  }
  return exterior;
}
function FromRecord6(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Decode6(direction, context, type3, value) : Encode6(direction, context, type3, value);
}

// typebox/build/value/codec/from_ref.mjs
function ResolveRef2(direction, context, type3, value) {
  return exports_guard.HasPropertyKey(context, type3.$ref) ? FromType23(direction, context, context[type3.$ref], value) : value;
}
function FromRef8(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Callback(direction, context, type3, ResolveRef2(direction, context, type3, value)) : ResolveRef2(direction, context, type3, Callback(direction, context, type3, value));
}

// typebox/build/value/codec/from_tuple.mjs
function Decode7(direction, context, type3, value) {
  if (!exports_guard.IsArray(value))
    return value;
  for (let i = 0;i < Math.min(type3.items.length, value.length); i++) {
    value[i] = FromType23(direction, context, type3.items[i], value[i]);
  }
  return Callback(direction, context, type3, value);
}
function Encode7(direction, context, type3, value) {
  const exterior = Callback(direction, context, type3, value);
  if (!exports_guard.IsArray(exterior))
    return value;
  for (let i = 0;i < Math.min(type3.items.length, exterior.length); i++) {
    exterior[i] = FromType23(direction, context, type3.items[i], exterior[i]);
  }
  return exterior;
}
function FromTuple8(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Decode7(direction, context, type3, value) : Encode7(direction, context, type3, value);
}

// typebox/build/value/codec/from_union.mjs
function Decode8(direction, context, type3, value) {
  for (const schema5 of type3.anyOf) {
    if (!Check2(context, schema5, value))
      continue;
    const variant = FromType23(direction, context, schema5, value);
    return Callback(direction, context, type3, variant);
  }
  return value;
}
function Encode8(direction, context, type3, value) {
  const exterior = Callback(direction, context, type3, value);
  for (const schema5 of type3.anyOf) {
    const variant = FromType23(direction, context, schema5, Clone2(exterior));
    if (!Check2(context, schema5, variant))
      continue;
    return variant;
  }
  return exterior;
}
function FromUnion12(direction, context, type3, value) {
  return exports_guard.IsEqual(direction, "Decode") ? Decode8(direction, context, type3, value) : Encode8(direction, context, type3, value);
}

// typebox/build/value/codec/from_type.mjs
function FromType23(direction, context, type3, value) {
  return IsArray3(type3) ? FromArray10(direction, context, type3, value) : IsCyclic(type3) ? FromCyclic9(direction, context, type3, value) : IsIntersect(type3) ? FromIntersect9(direction, context, type3, value) : IsObject3(type3) ? FromObject14(direction, context, type3, value) : IsRecord(type3) ? FromRecord6(direction, context, type3, value) : IsRef2(type3) ? FromRef8(direction, context, type3, value) : IsTuple(type3) ? FromTuple8(direction, context, type3, value) : IsUnion(type3) ? FromUnion12(direction, context, type3, value) : Callback(direction, context, type3, value);
}

// typebox/build/value/codec/decode.mjs
class DecodeError extends AssertError {
  constructor(value, errors3) {
    super("Decode", value, errors3);
  }
}
function Assert2(context, type3, value) {
  if (!Check2(context, type3, value))
    throw new DecodeError(value, Errors2(context, type3, value));
  return value;
}
function DecodeUnsafe(context, type3, value) {
  const sorted = exports_settings.Get().unionPrioritySort ? UnionPrioritySort(type3) : type3;
  return FromType23("Decode", context, sorted, value);
}
var Decoder = Pipeline([
  (_context2, _type, value) => Clone2(value),
  (context, type3, value) => Default(context, type3, value),
  (context, type3, value) => Convert(context, type3, value),
  (context, type3, value) => Clean(context, type3, value),
  (context, type3, value) => Assert2(context, type3, value),
  (context, type3, value) => DecodeUnsafe(context, type3, value)
]);
function Decode9(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  return Decoder(context, type3, value);
}
// typebox/build/value/codec/encode.mjs
class EncodeError extends AssertError {
  constructor(value, errors3) {
    super("Encode", value, errors3);
  }
}
function Assert3(context, type3, value) {
  if (!Check2(context, type3, value))
    throw new EncodeError(value, Errors2(context, type3, value));
  return value;
}
function EncodeUnsafe(context, type3, value) {
  const sorted = exports_settings.Get().unionPrioritySort ? UnionPrioritySort(type3) : type3;
  return FromType23("Encode", context, sorted, value);
}
var Encoder = Pipeline([
  (_context2, _type, value) => Clone2(value),
  (context, type3, value) => EncodeUnsafe(context, type3, value),
  (context, type3, value) => Default(context, type3, value),
  (context, type3, value) => Convert(context, type3, value),
  (context, type3, value) => Clean(context, type3, value),
  (context, type3, value) => Assert3(context, type3, value)
]);
function Encode9(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  return Encoder(context, type3, value);
}
// typebox/build/value/codec/has.mjs
function FromArray11(context, type3) {
  return IsCodec(type3) || FromType24(context, type3.items);
}
function FromCyclic10(context, type3) {
  return IsCodec(type3) || FromRef9({ ...context, ...type3.$defs }, Ref2(type3.$ref));
}
function FromIntersect10(context, type3) {
  return IsCodec(type3) || type3.allOf.some((type4) => FromType24(context, type4));
}
function FromObject15(context, type3) {
  return IsCodec(type3) || exports_guard.Keys(type3.properties).some((key) => {
    return FromType24(context, type3.properties[key]);
  });
}
function FromRecord7(context, type3) {
  return IsCodec(type3) || FromType24(context, RecordValue(type3));
}
function FromRef9(context, type3) {
  if (visited.has(type3.$ref))
    return false;
  visited.add(type3.$ref);
  return IsCodec(type3) || exports_guard.HasPropertyKey(context, type3.$ref) && FromType24(context, context[type3.$ref]);
}
function FromTuple9(context, type3) {
  return IsCodec(type3) || type3.items.some((type4) => FromType24(context, type4));
}
function FromUnion13(context, type3) {
  return IsCodec(type3) || type3.anyOf.some((type4) => FromType24(context, type4));
}
function FromType24(context, type3) {
  return IsArray3(type3) ? FromArray11(context, type3) : IsCyclic(type3) ? FromCyclic10(context, type3) : IsIntersect(type3) ? FromIntersect10(context, type3) : IsObject3(type3) ? FromObject15(context, type3) : IsRecord(type3) ? FromRecord7(context, type3) : IsRef2(type3) ? FromRef9(context, type3) : IsTuple(type3) ? FromTuple9(context, type3) : IsUnion(type3) ? FromUnion13(context, type3) : IsCodec(type3);
}
var visited = new Set;
function HasCodec(...args) {
  const [context, type3] = exports_arguments.Match(args, {
    2: (context2, type4) => [context2, type4],
    1: (type4) => [{}, type4]
  });
  visited.clear();
  return FromType24(context, type3);
}
// typebox/build/value/create/error.mjs
class CreateError extends Error {
  constructor(type3, message) {
    super(message);
    this.type = type3;
  }
}
// typebox/build/value/create/from_default.mjs
function FromDefault2(_context2, schema5) {
  return exports_guard.IsFunction(schema5.default) ? schema5.default(schema5) : exports_guard.IsObject(schema5.default) ? Clone2(schema5.default) : schema5.default;
}

// typebox/build/value/create/from_array.mjs
function FromArray12(context, type3) {
  if (IsUniqueItems(type3) && !IsDefault(type3))
    throw new CreateError(type3, "Arrays with uniqueItems constraints must specify a default annotation");
  const length = IsMinItems(type3) ? type3.minItems : 0;
  return Array.from({ length }, () => FromType25(context, type3.items));
}

// typebox/build/value/create/from_bigint.mjs
function FromBigInt7(_context2, type3) {
  return IsExclusiveMinimum(type3) ? BigInt(type3.exclusiveMinimum) + BigInt(1) : IsMinimum(type3) ? BigInt(type3.minimum) : BigInt(0);
}

// typebox/build/value/create/from_boolean.mjs
function FromBoolean7(_context2, _type) {
  return false;
}

// typebox/build/value/create/from_constructor.mjs
function FromConstructor2(context, type3) {
  const instanceType = FromType25(context, type3.instanceType);
  return class {
    constructor() {
      Object.assign(this, instanceType);
    }
  };
}

// typebox/build/value/create/from_cyclic.mjs
function FromCyclic11(context, type3) {
  return FromType25({ ...context, ...type3.$defs }, Ref2(type3.$ref));
}

// typebox/build/value/create/from_enum.mjs
function FromEnum4(context, type3) {
  return FromType25(context, Evaluate2(type3));
}

// typebox/build/value/create/from_function.mjs
function FromFunction2(context, type3) {
  const returnType = FromType25(context, type3.returnType);
  return () => returnType;
}

// typebox/build/value/create/from_integer.mjs
function FromInteger2(_context2, type3) {
  return IsExclusiveMinimum(type3) && exports_guard.IsNumber(type3.exclusiveMinimum) ? type3.exclusiveMinimum + 1 : IsMinimum(type3) ? type3.minimum : 0;
}

// typebox/build/value/create/from_intersect.mjs
function FromIntersect11(context, type3) {
  const instantiated = Instantiate(context, type3);
  const evaluated = Evaluate2(instantiated);
  return FromType25(context, evaluated);
}

// typebox/build/value/create/from_literal.mjs
function FromLiteral7(_context2, type3) {
  return type3.const;
}

// typebox/build/value/create/from_never.mjs
function FromNever(_context2, type3) {
  throw new CreateError(type3, "Cannot create TNever types");
}

// typebox/build/value/create/from_null.mjs
function FromNull3(_context2, _type) {
  return null;
}

// typebox/build/value/create/from_number.mjs
function FromNumber6(_context2, type3) {
  return IsExclusiveMinimum(type3) && exports_guard.IsNumber(type3.exclusiveMinimum) ? type3.exclusiveMinimum + 1 : IsMinimum(type3) ? type3.minimum : 0;
}

// typebox/build/value/create/from_object.mjs
function FromObject16(context, type3) {
  const required5 = exports_guard.IsUndefined(type3.required) ? [] : type3.required;
  return required5.reduce((result, key) => {
    return { ...result, [key]: FromType25(context, type3.properties[key]) };
  }, {});
}

// typebox/build/value/create/from_record.mjs
function FromRecord8(_context2, type3) {
  if (IsMinProperties(type3) && !IsDefault(type3))
    throw new CreateError(type3, "Record with the minProperties constraint must have a default annotation");
  return {};
}

// typebox/build/value/create/from_ref.mjs
function FromRef10(context, type3) {
  return exports_guard.HasPropertyKey(context, type3.$ref) ? FromType25(context, context[type3.$ref]) : (() => {
    throw new CreateError(type3, "Unable to deref Ref");
  })();
}

// typebox/build/value/create/from_string.mjs
function FromString8(_context2, type3) {
  const needsDefault = (IsPattern(type3) || IsFormat(type3)) && !IsDefault(type3);
  if (needsDefault)
    throw Error("Strings with format or pattern constraints must specify default");
  const minLength3 = IsMinLength4(type3) ? type3.minLength : 0;
  return "".padEnd(minLength3);
}

// typebox/build/value/create/from_symbol.mjs
function FromSymbol2(_context2, _type) {
  return Symbol();
}

// typebox/build/value/create/from_template_literal.mjs
function FromTemplateLiteral5(context, type3) {
  const decoded = TemplateLiteralDecode(type3.pattern);
  if (IsString4(decoded))
    throw new CreateError(type3, "Unable to create TemplateLiteral due to infinite type expansion");
  return FromType25(context, decoded);
}

// typebox/build/value/create/from_tuple.mjs
function FromTuple10(context, type3) {
  return Array.from({ length: type3.minItems }, (_, i) => FromType25(context, type3.items[i]));
}

// typebox/build/value/create/from_undefined.mjs
function FromUndefined3(_context2, _type) {
  return;
}

// typebox/build/value/create/from_union.mjs
function FromUnion14(context, type3) {
  if (exports_guard.IsEqual(type3.anyOf.length, 0)) {
    throw Error("Unable to create Union with no variants");
  }
  return FromType25(context, type3.anyOf[0]);
}

// typebox/build/value/create/from_void.mjs
function FromVoid2(_context2, _type) {
  return;
}

// typebox/build/value/create/from_type.mjs
function FromType25(context, type3) {
  return IsDefault(type3) ? FromDefault2(context, type3) : IsArray3(type3) ? FromArray12(context, type3) : IsBigInt3(type3) ? FromBigInt7(context, type3) : IsBoolean4(type3) ? FromBoolean7(context, type3) : IsConstructor3(type3) ? FromConstructor2(context, type3) : IsCyclic(type3) ? FromCyclic11(context, type3) : IsEnum2(type3) ? FromEnum4(context, type3) : IsFunction3(type3) ? FromFunction2(context, type3) : IsInteger3(type3) ? FromInteger2(context, type3) : IsIntersect(type3) ? FromIntersect11(context, type3) : IsLiteral(type3) ? FromLiteral7(context, type3) : IsNever(type3) ? FromNever(context, type3) : IsNull3(type3) ? FromNull3(context, type3) : IsNumber4(type3) ? FromNumber6(context, type3) : IsObject3(type3) ? FromObject16(context, type3) : IsRecord(type3) ? FromRecord8(context, type3) : IsRef2(type3) ? FromRef10(context, type3) : IsString4(type3) ? FromString8(context, type3) : IsSymbol3(type3) ? FromSymbol2(context, type3) : IsTemplateLiteral(type3) ? FromTemplateLiteral5(context, type3) : IsTuple(type3) ? FromTuple10(context, type3) : IsUndefined3(type3) ? FromUndefined3(context, type3) : IsUnion(type3) ? FromUnion14(context, type3) : IsVoid(type3) ? FromVoid2(context, type3) : undefined;
}

// typebox/build/value/create/create.mjs
function Create2(...args) {
  const [context, type3] = exports_arguments.Match(args, {
    2: (context2, type4) => [context2, type4],
    1: (type4) => [{}, type4]
  });
  return FromType25(context, type3);
}
// typebox/build/value/equal/equal.mjs
function Equal(left, right) {
  return exports_guard.IsDeepEqual(left, right);
}
// typebox/build/value/hash/hash.mjs
function Hash2(value) {
  return exports_hash.Hash(value);
}
// typebox/build/value/parse/parse.mjs
class ParseError extends AssertError {
  constructor(value, errors3) {
    super("Parse", value, errors3);
  }
}
function Assert4(context, type3, value) {
  if (!Check2(context, type3, value))
    throw new ParseError(value, Errors2(context, type3, value));
  return value;
}
var Parser = Pipeline([
  (_context2, _type, value) => Clone2(value),
  (context, type3, value) => Default(context, type3, value),
  (context, type3, value) => Convert(context, type3, value),
  (context, type3, value) => Clean(context, type3, value),
  (context, type3, value) => Assert4(context, type3, value)
]);
function Parse(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  const checked = Check2(context, type3, value);
  if (checked)
    return value;
  if (exports_settings.Get().correctiveParse)
    return Parser(context, type3, value);
  throw new ParseError(value, Errors2(context, type3, value));
}
// typebox/build/value/delta/diff.mjs
function CreateUpdate(path, value) {
  return { type: "update", path, value };
}
function CreateInsert(path, value) {
  return { type: "insert", path, value };
}
function CreateDelete(path) {
  return { type: "delete", path };
}
function AssertCanDiffObject(value) {
  if (exports_guard.IsObject(value) && exports_guard.IsEqual(exports_guard.Symbols(value).length, 0))
    return;
  throw new Error("Cannot create diffs for objects with symbols keys");
}
function* FromObject17(path, left, right) {
  if (!exports_guard.IsObject(right) || exports_guard.IsArray(right))
    return yield CreateUpdate(path, right);
  AssertCanDiffObject(left);
  AssertCanDiffObject(right);
  const leftKeys = exports_guard.Keys(left);
  const rightKeys = exports_guard.Keys(right);
  for (const key of rightKeys) {
    if (exports_guard.HasPropertyKey(left, key))
      continue;
    if (exports_guard.IsUnsafePropertyKey(key))
      continue;
    yield CreateInsert(`${path}/${key}`, right[key]);
  }
  for (const key of leftKeys) {
    if (!exports_guard.HasPropertyKey(right, key))
      continue;
    if (exports_guard.IsUnsafePropertyKey(key))
      continue;
    if (Equal(left, right))
      continue;
    yield* FromValue4(`${path}/${key}`, left[key], right[key]);
  }
  for (const key of leftKeys) {
    if (exports_guard.HasPropertyKey(right, key))
      continue;
    if (exports_guard.IsUnsafePropertyKey(key))
      continue;
    yield CreateDelete(`${path}/${key}`);
  }
}
function* FromArray13(path, left, right) {
  if (!exports_guard.IsArray(right))
    return yield CreateUpdate(path, right);
  for (let i = 0;i < Math.min(left.length, right.length); i++) {
    yield* FromValue4(`${path}/${i}`, left[i], right[i]);
  }
  for (let i = 0;i < right.length; i++) {
    if (i < left.length)
      continue;
    yield CreateInsert(`${path}/${i}`, right[i]);
  }
  for (let i = left.length - 1;i >= 0; i--) {
    if (i < right.length)
      continue;
    yield CreateDelete(`${path}/${i}`);
  }
}
function* FromTypedArray2(path, left, right) {
  const typeLeft = globalThis.Object.getPrototypeOf(left).constructor.name;
  const typeRight = globalThis.Object.getPrototypeOf(right).constructor.name;
  const predicate = exports_globals.IsTypeArray(right) && exports_guard.IsEqual(left.length, right.length) && exports_guard.IsEqual(typeLeft, typeRight);
  if (predicate) {
    for (let index3 = 0;index3 < Math.min(left.length, right.length); index3++) {
      yield* FromValue4(`${path}/${index3}`, left[index3], right[index3]);
    }
  } else {
    return yield CreateUpdate(path, right);
  }
}
function* FromUnknown(path, left, right) {
  if (left === right)
    return;
  yield CreateUpdate(path, right);
}
function* FromValue4(path, left, right) {
  return exports_globals.IsTypeArray(left) ? yield* FromTypedArray2(path, left, right) : exports_guard.IsArray(left) ? yield* FromArray13(path, left, right) : exports_guard.IsObject(left) ? yield* FromObject17(path, left, right) : yield* FromUnknown(path, left, right);
}
function Diff(current, next) {
  return [...FromValue4("", current, next)];
}
// typebox/build/value/delta/edit.mjs
var Insert2 = _Object_({
  type: Literal("insert"),
  path: String2(),
  value: Unknown()
});
var Update2 = Object({
  type: Literal("update"),
  path: String2(),
  value: Unknown()
});
var Delete2 = _Object_({
  type: Literal("delete"),
  path: String2()
});
var Edit = Union([Insert2, Update2, Delete2]);
// typebox/build/value/delta/patch.mjs
function IsRoot(edits) {
  return edits.length > 0 && edits[0].path === "" && edits[0].type === "update";
}
function IsEmpty(edits) {
  return edits.length === 0;
}
function Patch(current, edits) {
  if (IsRoot(edits))
    return Clone2(edits[0].value);
  if (IsEmpty(edits))
    return Clone2(current);
  const clone3 = Clone2(current);
  for (const edit of edits) {
    switch (edit.type) {
      case "insert": {
        exports_pointer.Set(clone3, edit.path, edit.value);
        break;
      }
      case "update": {
        exports_pointer.Set(clone3, edit.path, edit.value);
        break;
      }
      case "delete": {
        exports_pointer.Delete(clone3, edit.path);
        break;
      }
    }
  }
  return clone3;
}
// typebox/build/value/repair/error.mjs
class RepairError extends Error {
  constructor(context, type3, value, message) {
    super(message);
    this.context = context;
    this.type = type3;
    this.value = value;
  }
}

// typebox/build/value/repair/from_array.mjs
function MakeUnique(values) {
  const [hashes, result] = [new Set, []];
  for (const value of values) {
    const hash2 = Hash2(value);
    if (hashes.has(hash2))
      continue;
    hashes.add(hash2);
    result.push(value);
  }
  return result;
}
function FromArray14(context, type3, value) {
  if (Check2(context, type3, value))
    return value;
  const created = exports_guard.IsArray(value) ? value : Create2(context, type3);
  const minimum3 = IsMinItems(type3) && created.length < type3.minItems ? [...created, ...Array.from({ length: type3.minItems - created.length }, () => Create2(context, type3))] : created;
  const maximum3 = IsMaxItems(type3) && minimum3.length > type3.maxItems ? minimum3.slice(0, type3.maxItems) : minimum3;
  const repaired = maximum3.map((value2) => FromType26(context, type3.items, value2));
  if (!IsUniqueItems(type3) || IsUniqueItems(type3) && !exports_guard.IsEqual(type3.uniqueItems, true))
    return repaired;
  const unique = MakeUnique(repaired);
  if (!Check2(context, type3, unique))
    throw new RepairError(context, type3, value, "Failed to repair Array due to uniqueItems constraint");
  return unique;
}

// typebox/build/value/repair/from_enum.mjs
function FromEnum5(context, type3, value) {
  return FromType26(context, Evaluate2(type3), value);
}

// typebox/build/value/repair/from_intersect.mjs
function FromIntersect12(context, type3, value) {
  const instantiated = Instantiate(context, type3);
  const evaluated = Evaluate2(instantiated);
  return FromType26(context, evaluated, value);
}

// typebox/build/value/repair/from_object.mjs
function FromObject18(context, type3, value) {
  if (Check2(context, type3, value))
    return value;
  if (!exports_guard.IsObjectNotArray(value))
    return Create2(context, type3);
  const required5 = new Set(exports_guard.IsUndefined(type3.required) ? [] : type3.required);
  const result = {};
  for (const [key, schema5] of exports_guard.Entries(type3.properties)) {
    if (!required5.has(key) && exports_guard.IsUndefined(value[key]))
      continue;
    result[key] = key in value ? FromType26(context, schema5, value[key]) : Create2(context, schema5);
  }
  const evaluatedKeys = exports_guard.Keys(type3.properties);
  if (IsAdditionalProperties(type3) && exports_guard.IsObject(type3.additionalProperties)) {
    for (const key of exports_guard.Keys(value)) {
      if (evaluatedKeys.includes(key))
        continue;
      result[key] = FromType26(context, type3.additionalProperties, value[key]);
    }
  }
  return result;
}

// typebox/build/value/repair/from_record.mjs
function FromRecord9(context, type3, value) {
  if (Check2(context, type3, value))
    return value;
  if (exports_guard.IsNull(value) || !exports_guard.IsObject(value) || exports_guard.IsArray(value))
    return Create2(context, type3);
  const recordKey = new RegExp(RecordPattern(type3));
  const recordValue = RecordValue(type3);
  const evaluatedKeys = new Set;
  const result = {};
  for (const [key, value_] of exports_guard.Entries(value)) {
    if (!recordKey.test(key))
      continue;
    result[key] = FromType26(context, recordValue, value_);
    evaluatedKeys.add(key);
  }
  if (IsAdditionalProperties(type3)) {
    for (const key of exports_guard.Keys(value)) {
      if (evaluatedKeys.has(key))
        continue;
      result[key] = FromType26(context, type3.additionalProperties, value[key]);
    }
  }
  return result;
}

// typebox/build/value/repair/from_ref.mjs
function FromRef11(context, type3, value) {
  return exports_guard.HasPropertyKey(context, type3.$ref) ? FromType26(context, context[type3.$ref], value) : (() => {
    throw new RepairError(context, type3, value, "Unable to de-reference target type");
  })();
}

// typebox/build/value/repair/from_template_literal.mjs
function FromTemplateLiteral6(context, type3, value) {
  const decoded = TemplateLiteralDecode(type3.pattern);
  return FromType26(context, decoded, value);
}

// typebox/build/value/repair/from_tuple.mjs
function FromTuple11(context, schema5, value) {
  if (Check2(context, schema5, value))
    return value;
  if (!exports_guard.IsArray(value))
    return Create2(context, schema5);
  return schema5.items.map((schema6, index3) => FromType26(context, schema6, value[index3]));
}

// typebox/build/value/shared/union_score_select.mjs
function Deref(context, type3, value) {
  return IsRef2(type3) ? exports_guard.HasPropertyKey(context, type3.$ref) ? Deref(context, context[type3.$ref], value) : (() => {
    throw new Error("Unable to Deref target");
  })() : type3;
}
function ScoreVariant(context, type3, value) {
  if (!(IsObject3(type3) && exports_guard.IsObject(value)))
    return 0;
  const keys2 = exports_guard.Keys(value);
  const entries = exports_guard.Entries(type3.properties);
  return entries.reduce((result, [key, schema5]) => {
    const literal2 = IsLiteral(schema5) && exports_guard.IsEqual(schema5.const, value[key]) ? 100 : 0;
    const checks = Check2(context, schema5, value[key]) ? 10 : 0;
    const exists = keys2.includes(key) ? 1 : 0;
    return result + (literal2 + checks + exists);
  }, 0);
}
function UnionScoreSelect(context, type3, value) {
  const schemas = type3.anyOf.map((schema5) => Deref(context, schema5, value));
  let [select, best] = [schemas[0], 0];
  for (const schema5 of schemas) {
    const score = ScoreVariant(context, schema5, value);
    if (score > best) {
      select = schema5;
      best = score;
    }
  }
  return select;
}

// typebox/build/value/repair/from_union.mjs
function RepairUnion(context, type3, value) {
  const union3 = Union(Flatten(type3.anyOf));
  const schema5 = UnionScoreSelect(context, union3, value);
  return FromType26(context, schema5, value);
}
function FromUnion15(context, type3, value) {
  if (Check2(context, type3, value))
    return Clone2(value);
  if (IsDefault(type3))
    return Create2(context, type3);
  return RepairUnion(context, type3, value);
}

// typebox/build/value/repair/from_unknown.mjs
function FromUnknown2(context, type3, value) {
  if (Check2(context, type3, value))
    return value;
  const converted = Convert(context, type3, value);
  if (Check2(context, type3, converted))
    return converted;
  return Create2(context, type3);
}

// typebox/build/value/repair/from_type.mjs
function AssertRepairableValue(context, type3, value) {
  const unsupported = exports_globals.IsDate(value) || exports_globals.IsMap(value) || exports_globals.IsSet(value) || exports_globals.IsTypeArray(value) || exports_guard.IsConstructor(value) || exports_guard.IsFunction(value);
  if (unsupported) {
    throw new RepairError(context, type3, value, "Value is not repairable");
  }
}
function AssertRepairableType(context, type3, value) {
  const unsupported = IsConstructor3(type3) || IsFunction3(type3) || IsNever(type3);
  if (unsupported) {
    throw new RepairError(context, type3, value, "Type is not repairable");
  }
}
function CreateWhenUndefined(context, type3, value) {
  return exports_guard.IsUndefined(value) && !IsUndefined3(type3) ? Create2(context, type3) : value;
}
function FinalizeRepair(context, type3, repaired) {
  return IsRefine2(type3) ? Check2(context, type3, repaired) ? repaired : Create2(context, type3) : repaired;
}
function FromType26(context, type3, value) {
  AssertRepairableValue(context, type3, value);
  AssertRepairableType(context, type3, value);
  const candidate = CreateWhenUndefined(context, type3, value);
  const repaired = IsArray3(type3) ? FromArray14(context, type3, candidate) : IsEnum2(type3) ? FromEnum5(context, type3, candidate) : IsIntersect(type3) ? FromIntersect12(context, type3, candidate) : IsObject3(type3) ? FromObject18(context, type3, candidate) : IsRecord(type3) ? FromRecord9(context, type3, candidate) : IsRef2(type3) ? FromRef11(context, type3, candidate) : IsTemplateLiteral(type3) ? FromTemplateLiteral6(context, type3, candidate) : IsTuple(type3) ? FromTuple11(context, type3, candidate) : IsUnion(type3) ? FromUnion15(context, type3, candidate) : FromUnknown2(context, type3, candidate);
  return FinalizeRepair(context, type3, repaired);
}

// typebox/build/value/repair/repair.mjs
function Repair(...args) {
  const [context, type3, value] = exports_arguments.Match(args, {
    3: (context2, type4, value2) => [context2, type4, value2],
    2: (type4, value2) => [{}, type4, value2]
  });
  const repaired = FromType26(context, type3, value);
  Assert(context, type3, repaired);
  return repaired;
}
// typebox/build/value/value.mjs
var exports_value = {};
__export(exports_value, {
  Repair: () => Repair,
  Pointer: () => exports_pointer,
  Patch: () => Patch,
  Parse: () => Parse,
  Hash: () => Hash2,
  HasCodec: () => HasCodec,
  Errors: () => Errors2,
  Equal: () => Equal,
  Encode: () => Encode9,
  Diff: () => Diff,
  Default: () => Default,
  Decode: () => Decode9,
  Create: () => Create2,
  Convert: () => Convert,
  Clone: () => Clone2,
  Clean: () => Clean,
  Check: () => Check2,
  Assert: () => Assert
});
// typebox/build/compile/validator.mjs
class Validator {
  constructor(context, type3) {
    this.hasCodec = HasCodec(context, type3);
    this.buildResult = Build(context, type3);
    this.evaluateResult = this.buildResult.Evaluate();
  }
  IsAccelerated() {
    return this.evaluateResult.IsAccelerated();
  }
  Context() {
    return this.buildResult.Context();
  }
  Type() {
    return this.buildResult.Schema();
  }
  Code() {
    return this.evaluateResult.Code();
  }
  Check(value) {
    return this.evaluateResult.Check(value);
  }
  Parse(value) {
    const checked = this.Check(value);
    if (checked)
      return value;
    if (exports_settings.Get().correctiveParse)
      return Parser(this.Context(), this.Type(), value);
    throw new ParseError(value, this.Errors(value));
  }
  Errors(value) {
    if (this.IsAccelerated() && this.Check(value))
      return [];
    return Errors2(this.Context(), this.Type(), value);
  }
  Clean(value) {
    return Clean(this.Context(), this.Type(), value);
  }
  Convert(value) {
    return Convert(this.Context(), this.Type(), value);
  }
  Create() {
    return Create2(this.Context(), this.Type());
  }
  Default(value) {
    return Default(this.Context(), this.Type(), value);
  }
  Decode(value) {
    const result = this.hasCodec ? Decode9(this.Context(), this.Type(), value) : this.Parse(value);
    return result;
  }
  Encode(value) {
    const result = this.hasCodec ? Encode9(this.Context(), this.Type(), value) : this.Parse(value);
    return result;
  }
}

// typebox/build/compile/compile.mjs
function Compile(...args) {
  const [context, type3] = exports_arguments.Match(args, {
    2: (context2, type4) => [context2, type4],
    1: (type4) => [{}, type4]
  });
  return new Validator(context, type3);
}
// packages/ai/src/utils/validation.ts
var validatorCache = new WeakMap;
var TYPEBOX_KIND = Symbol.for("TypeBox.Kind");
function getSchemaTypes(schema5) {
  if (typeof schema5.type === "string") {
    return [schema5.type];
  }
  if (Array.isArray(schema5.type)) {
    return schema5.type.filter((type3) => typeof type3 === "string");
  }
  return [];
}
function matchesJsonType(value, type3) {
  switch (type3) {
    case "number":
      return typeof value === "number";
    case "integer":
      return typeof value === "number" && Number.isInteger(value);
    case "boolean":
      return typeof value === "boolean";
    case "string":
      return typeof value === "string";
    case "null":
      return value === null;
    case "array":
      return Array.isArray(value);
    case "object":
      return typeof value === "object" && value !== null && !Array.isArray(value);
    default:
      return false;
  }
}
function getSubSchemaValidator(schema5) {
  try {
    return getValidator(schema5);
  } catch {
    return;
  }
}
function coercePrimitiveByType(value, type3) {
  switch (type3) {
    case "number": {
      if (value === null) {
        return 0;
      }
      if (typeof value === "string" && value.trim() !== "") {
        const parsed = Number(value);
        if (Number.isFinite(parsed)) {
          return parsed;
        }
      }
      if (typeof value === "boolean") {
        return value ? 1 : 0;
      }
      return value;
    }
    case "integer": {
      if (value === null) {
        return 0;
      }
      if (typeof value === "string" && value.trim() !== "") {
        const parsed = Number(value);
        if (Number.isInteger(parsed)) {
          return parsed;
        }
      }
      if (typeof value === "boolean") {
        return value ? 1 : 0;
      }
      return value;
    }
    case "boolean": {
      if (value === null) {
        return false;
      }
      if (typeof value === "string") {
        if (value === "true") {
          return true;
        }
        if (value === "false") {
          return false;
        }
      }
      if (typeof value === "number") {
        if (value === 1) {
          return true;
        }
        if (value === 0) {
          return false;
        }
      }
      return value;
    }
    case "string": {
      if (value === null) {
        return "";
      }
      if (typeof value === "number" || typeof value === "boolean") {
        return String(value);
      }
      return value;
    }
    case "null": {
      if (value === "" || value === 0 || value === false) {
        return null;
      }
      return value;
    }
    default:
      return value;
  }
}
function applySchemaObjectCoercion(value, schema5) {
  const properties4 = schema5.properties;
  const definedKeys = new Set(properties4 ? Object.keys(properties4) : []);
  if (properties4) {
    for (const [key, propertySchema] of Object.entries(properties4)) {
      if (!(key in value)) {
        continue;
      }
      value[key] = coerceWithJsonSchema(value[key], propertySchema);
    }
  }
  if (schema5.additionalProperties && typeof schema5.additionalProperties === "object") {
    for (const [key, propertyValue] of Object.entries(value)) {
      if (definedKeys.has(key)) {
        continue;
      }
      value[key] = coerceWithJsonSchema(propertyValue, schema5.additionalProperties);
    }
  }
}
function applySchemaArrayCoercion(value, schema5) {
  if (Array.isArray(schema5.items)) {
    for (let index3 = 0;index3 < value.length; index3++) {
      const itemSchema = schema5.items[index3];
      if (!itemSchema) {
        continue;
      }
      value[index3] = coerceWithJsonSchema(value[index3], itemSchema);
    }
    return;
  }
  if (schema5.items && typeof schema5.items === "object") {
    for (let index3 = 0;index3 < value.length; index3++) {
      value[index3] = coerceWithJsonSchema(value[index3], schema5.items);
    }
  }
}
function coerceWithUnionSchema(value, schemas) {
  for (const schema5 of schemas) {
    const validator2 = getSubSchemaValidator(schema5);
    if (validator2?.Check(value)) {
      return value;
    }
  }
  for (const schema5 of schemas) {
    const candidate = structuredClone(value);
    const coerced = coerceWithJsonSchema(candidate, schema5);
    const validator2 = getSubSchemaValidator(schema5);
    if (validator2?.Check(coerced)) {
      return coerced;
    }
  }
  return value;
}
function coerceWithJsonSchema(value, schema5) {
  let nextValue = value;
  if (Array.isArray(schema5.allOf)) {
    for (const nested of schema5.allOf) {
      nextValue = coerceWithJsonSchema(nextValue, nested);
    }
  }
  if (Array.isArray(schema5.anyOf)) {
    nextValue = coerceWithUnionSchema(nextValue, schema5.anyOf);
  }
  if (Array.isArray(schema5.oneOf)) {
    nextValue = coerceWithUnionSchema(nextValue, schema5.oneOf);
  }
  const schemaTypes = getSchemaTypes(schema5);
  const matchesUnionMember = schemaTypes.length > 1 && schemaTypes.some((schemaType) => matchesJsonType(nextValue, schemaType));
  if (schemaTypes.length > 0 && !matchesUnionMember) {
    for (const schemaType of schemaTypes) {
      const candidate = coercePrimitiveByType(nextValue, schemaType);
      if (candidate !== nextValue) {
        nextValue = candidate;
        break;
      }
    }
  }
  if (schemaTypes.includes("object") && typeof nextValue === "object" && nextValue !== null && !Array.isArray(nextValue)) {
    applySchemaObjectCoercion(nextValue, schema5);
  }
  if (schemaTypes.includes("array") && Array.isArray(nextValue)) {
    applySchemaArrayCoercion(nextValue, schema5);
  }
  return nextValue;
}
function normalizeOptionalNulls(value, schema5) {
  if (Array.isArray(value)) {
    if (Array.isArray(schema5.items)) {
      for (let index3 = 0;index3 < value.length; index3++) {
        const itemSchema = schema5.items[index3];
        if (itemSchema)
          normalizeOptionalNulls(value[index3], itemSchema);
      }
    } else if (schema5.items) {
      for (const item of value)
        normalizeOptionalNulls(item, schema5.items);
    }
    return;
  }
  if (typeof value !== "object" || value === null || !schema5.properties)
    return;
  const object3 = value;
  const required5 = new Set(schema5.required ?? []);
  for (const [key, propertySchema] of Object.entries(schema5.properties)) {
    if (!(key in object3))
      continue;
    if (object3[key] === null && !required5.has(key) && typeof propertySchema.$ref !== "string" && getSubSchemaValidator(propertySchema)?.Check(null) === false) {
      delete object3[key];
    } else {
      normalizeOptionalNulls(object3[key], propertySchema);
    }
  }
}
function getValidator(schema5) {
  const key = schema5;
  const cached = validatorCache.get(key);
  if (cached) {
    return cached;
  }
  const validator2 = Compile(schema5);
  validatorCache.set(key, validator2);
  return validator2;
}
function formatValidationPath(error2) {
  if (error2.keyword === "required") {
    const requiredProperties = error2.params.requiredProperties;
    const requiredProperty = requiredProperties?.[0];
    if (requiredProperty) {
      const basePath = error2.instancePath.replace(/^\//, "").replace(/\//g, ".");
      return basePath ? `${basePath}.${requiredProperty}` : requiredProperty;
    }
  }
  const path = error2.instancePath.replace(/^\//, "").replace(/\//g, ".");
  return path || "root";
}
function validateToolCall(tools, toolCall) {
  const tool = tools.find((t) => t.name === toolCall.name);
  if (!tool) {
    throw new Error(`Tool "${toolCall.name}" not found`);
  }
  return validateToolArguments(tool, toolCall);
}
function validateToolArguments(tool, toolCall) {
  const args = structuredClone(toolCall.arguments);
  normalizeOptionalNulls(args, tool.parameters);
  exports_value.Convert(tool.parameters, args);
  const validator2 = getValidator(tool.parameters);
  if (!Object.getOwnPropertySymbols(tool.parameters).includes(TYPEBOX_KIND)) {
    const coerced = coerceWithJsonSchema(args, tool.parameters);
    if (coerced !== args) {
      if (typeof args === "object" && args !== null && typeof coerced === "object" && coerced !== null) {
        for (const key of Object.keys(args)) {
          delete args[key];
        }
        Object.assign(args, coerced);
      } else {
        return validator2.Check(coerced) ? coerced : args;
      }
    }
  }
  if (validator2.Check(args)) {
    return args;
  }
  const errors4 = validator2.Errors(args).map((error2) => `  - ${formatValidationPath(error2)}: ${error2.message}`).join(`
`) || "Unknown validation error";
  const errorMessage = `Validation failed for tool "${toolCall.name}":
${errors4}

Received arguments:
${JSON.stringify(toolCall.arguments, null, 2)}`;
  throw new Error(errorMessage);
}
export {
  validateToolCall,
  validateToolArguments
};
