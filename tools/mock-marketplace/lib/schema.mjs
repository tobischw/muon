// A small JSON Schema (2020-12) validator for the keywords Muon's schemas use,
// so the tools stay dependency-free. Unsupported keywords are ignored, so keep
// docs/schemas/*.json within this list:
// type, enum, const, required, properties, additionalProperties, propertyNames,
// items, minItems, maxItems, uniqueItems, minLength, maxLength, pattern,
// minimum, maximum, format (date-time), $ref (#/$defs/... and, across files in
// docs/schemas, <file>#/$defs/...), anyOf, oneOf, not, if/then.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const SCHEMA_DIR = new URL("../../../docs/schemas/", import.meta.url);

const loaded = new Map();

export function loadSchema(name) {
  if (!loaded.has(name)) loaded.set(name, JSON.parse(readFileSync(fileURLToPath(new URL(name, SCHEMA_DIR)), "utf8")));
  return loaded.get(name);
}

/** Every way `value` breaks `schema`, as `path: message` strings. */
export function validate(schema, value) {
  const problems = [];
  check(schema, value, "$", schema, problems);
  return problems;
}

/** Every way `value` breaks one of `schema`'s `$defs`, e.g. an API schema's `searchResponse`. */
export function validateDef(schema, def, value) {
  if (!schema.$defs?.[def]) throw new Error(`The schema has no $defs/${def}`);
  const problems = [];
  check({ $ref: `#/$defs/${def}` }, value, "$", schema, problems);
  return problems;
}

function check(schema, value, path, root, problems) {
  if (schema === true || schema === undefined) return;
  if (schema === false) {
    problems.push(`${path}: not allowed`);
    return;
  }
  if (schema.$ref) {
    // A ref into another file switches the root, so that file's own local refs resolve there.
    const target = resolve(root, schema.$ref);
    check(target.schema, value, path, target.root, problems);
  }

  if (schema.type && !hasType(value, schema.type)) {
    problems.push(`${path}: expected ${schema.type}, got ${typeName(value)}`);
    return;
  }
  if (schema.enum && !schema.enum.some((option) => deepEqual(option, value))) {
    problems.push(`${path}: must be one of ${schema.enum.map((o) => JSON.stringify(o)).join(", ")}`);
  }
  if ("const" in schema && !deepEqual(schema.const, value)) {
    problems.push(`${path}: must be ${JSON.stringify(schema.const)}`);
  }
  if (typeof value === "string") checkString(schema, value, path, problems);
  if (typeof value === "number") checkNumber(schema, value, path, problems);
  if (Array.isArray(value)) checkArray(schema, value, path, root, problems);
  if (isObject(value)) checkObject(schema, value, path, root, problems);
  checkCombinators(schema, value, path, root, problems);
}

function checkString(schema, value, path, problems) {
  const length = [...value].length;
  if (schema.minLength !== undefined && length < schema.minLength) {
    problems.push(`${path}: must have at least ${schema.minLength} characters`);
  }
  if (schema.maxLength !== undefined && length > schema.maxLength) {
    problems.push(`${path}: must have at most ${schema.maxLength} characters`);
  }
  if (schema.pattern && !new RegExp(schema.pattern, "u").test(value)) {
    problems.push(`${path}: ${JSON.stringify(value)} doesn't match ${schema.pattern}`);
  }
  if (schema.format === "date-time" && !isDateTime(value)) {
    problems.push(`${path}: ${JSON.stringify(value)} isn't an RFC 3339 date-time`);
  }
}

function checkNumber(schema, value, path, problems) {
  if (schema.minimum !== undefined && value < schema.minimum) {
    problems.push(`${path}: must be at least ${schema.minimum}`);
  }
  if (schema.maximum !== undefined && value > schema.maximum) {
    problems.push(`${path}: must be at most ${schema.maximum}`);
  }
}

function checkArray(schema, value, path, root, problems) {
  if (schema.minItems !== undefined && value.length < schema.minItems) {
    problems.push(`${path}: must have at least ${schema.minItems} items`);
  }
  if (schema.maxItems !== undefined && value.length > schema.maxItems) {
    problems.push(`${path}: must have at most ${schema.maxItems} items`);
  }
  if (schema.uniqueItems) {
    const seen = new Set(value.map((item) => JSON.stringify(item)));
    if (seen.size !== value.length) problems.push(`${path}: items must be unique`);
  }
  if (schema.items) value.forEach((item, i) => check(schema.items, item, `${path}[${i}]`, root, problems));
}

function checkObject(schema, value, path, root, problems) {
  for (const key of schema.required ?? []) {
    if (!(key in value)) problems.push(`${path}: missing "${key}"`);
  }
  const properties = schema.properties ?? {};
  for (const [key, child] of Object.entries(value)) {
    const childPath = `${path}.${key}`;
    if (schema.propertyNames) check(schema.propertyNames, key, `${childPath} (name)`, root, problems);
    if (key in properties) check(properties[key], child, childPath, root, problems);
    else if (schema.additionalProperties === false) problems.push(`${childPath}: unknown field`);
    else if (isObject(schema.additionalProperties)) check(schema.additionalProperties, child, childPath, root, problems);
  }
}

function checkCombinators(schema, value, path, root, problems) {
  const passes = (sub) => validateAt(sub, value, path, root).length === 0;
  if (schema.anyOf && !schema.anyOf.some(passes)) {
    problems.push(`${path}: matches none of the allowed forms`);
  }
  if (schema.oneOf) {
    const results = schema.oneOf.map((sub) => validateAt(sub, value, path, root));
    const matching = results.filter((r) => r.length === 0).length;
    if (matching === 0) {
      // The closest form's problems say the most.
      const closest = results.reduce((a, b) => (b.length < a.length ? b : a));
      problems.push(...closest);
    } else if (matching > 1) {
      problems.push(`${path}: matches more than one form`);
    }
  }
  if (schema.not && passes(schema.not)) problems.push(`${path}: is a form that isn't allowed`);
  if (schema.if && schema.then && passes(schema.if)) check(schema.then, value, path, root, problems);
}

function validateAt(schema, value, path, root) {
  const problems = [];
  check(schema, value, path, root, problems);
  return problems;
}

/** The schema a `$ref` names and the document it lives in. */
function resolve(root, ref) {
  const [file, pointer] = ref.split("#");
  if (pointer === undefined || !pointer.startsWith("/")) throw new Error(`Unsupported $ref ${ref}`);
  if (file && !/^[\w.-]+\.json$/.test(file)) throw new Error(`Only refs to files in docs/schemas are supported: ${ref}`);
  const document = file ? loadSchema(file) : root;
  const schema = pointer
    .slice(1)
    .split("/")
    .reduce((node, part) => {
      const next = node?.[part];
      if (next === undefined) throw new Error(`Unresolved $ref ${ref}`);
      return next;
    }, document);
  return { schema, root: document };
}

function hasType(value, type) {
  switch (type) {
    case "object":
      return isObject(value);
    case "array":
      return Array.isArray(value);
    case "string":
      return typeof value === "string";
    case "integer":
      return Number.isInteger(value);
    case "number":
      return typeof value === "number";
    case "boolean":
      return typeof value === "boolean";
    case "null":
      return value === null;
    default:
      throw new Error(`Unsupported type ${type}`);
  }
}

function typeName(value) {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value;
}

function isObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isDateTime(text) {
  return /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/.test(text) && !Number.isNaN(Date.parse(text));
}

export function deepEqual(a, b) {
  return JSON.stringify(canonical(a)) === JSON.stringify(canonical(b));
}

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (isObject(value)) {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((key) => [key, canonical(value[key])]),
    );
  }
  return value;
}
