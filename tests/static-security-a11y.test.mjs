import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");

const HTML = read("src/index.html");
const CSS = read("src/styles.css");
const MAIN_JS = read("src/main.js");
const TAURI_CONF = JSON.parse(read("src-tauri/tauri.conf.json"));
const CAPABILITIES = JSON.parse(read("src-tauri/capabilities/default.json"));

const VOID_TAGS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "param",
  "source",
  "track",
  "wbr",
]);

function stripJsComments(source) {
  let out = "";
  let i = 0;
  let state = "code"; // code | line | block | single | double | template

  while (i < source.length) {
    const ch = source[i];
    const next = source[i + 1];

    if (state === "code") {
      if (ch === "/" && next === "/") {
        state = "line";
        i += 2;
        continue;
      }
      if (ch === "/" && next === "*") {
        state = "block";
        i += 2;
        continue;
      }
      if (ch === "'") state = "single";
      else if (ch === '"') state = "double";
      else if (ch === "`") state = "template";
      out += ch;
      i += 1;
    } else if (state === "line") {
      if (ch === "\n") {
        state = "code";
        out += "\n";
      }
      i += 1;
    } else if (state === "block") {
      if (ch === "*" && next === "/") {
        state = "code";
        i += 2;
      } else {
        if (ch === "\n") out += "\n";
        i += 1;
      }
    } else {
      out += ch;
      if (ch === "\\") {
        if (i + 1 < source.length) {
          out += source[i + 1];
          i += 2;
          continue;
        }
      } else if (
        (state === "single" && ch === "'") ||
        (state === "double" && ch === '"') ||
        (state === "template" && ch === "`")
      ) {
        state = "code";
      }
      i += 1;
    }
  }
  return out;
}

function stripCssCommentsAndStrings(source) {
  let out = "";
  let i = 0;
  while (i < source.length) {
    const ch = source[i];
    const next = source[i + 1];
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < source.length && !(source[i] === "*" && source[i + 1] === "/")) {
        i += 1;
      }
      i += 2;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const quote = ch;
      i += 1;
      while (i < source.length) {
        if (source[i] === "\\") {
          i += 2;
          continue;
        }
        if (source[i] === quote) {
          i += 1;
          break;
        }
        i += 1;
      }
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

function tokenizeHtmlTags(html) {
  const withoutComments = html.replace(/<!--[\s\S]*?-->/g, "");
  const tags = [];
  const tagRe = /<(\/?)([a-zA-Z][a-zA-Z0-9-]*)((?:"[^"]*"|'[^']*'|[^'">])*)>/g;
  let match;
  while ((match = tagRe.exec(withoutComments)) !== null) {
    const [, closingSlash, rawName, rawAttrs] = match;
    const selfClosing = /\/\s*$/.test(rawAttrs);
    tags.push({
      name: rawName.toLowerCase(),
      closing: closingSlash === "/",
      selfClosing,
      rawAttrs,
      endIndex: tagRe.lastIndex,
      startIndex: match.index,
    });
  }
  return { tags, withoutComments };
}

function parseHexTokens(css, selectorFragment) {
  const start = css.indexOf(selectorFragment);
  assert.notEqual(start, -1, `Could not find CSS block "${selectorFragment}"`);
  const braceOpen = css.indexOf("{", start);
  const braceClose = css.indexOf("}", braceOpen);
  const body = css.slice(braceOpen + 1, braceClose);

  const tokens = {};
  const tokenRe = /(--[a-z0-9-]+)\s*:\s*(#[0-9a-fA-F]{6})\s*;/g;
  let match;
  while ((match = tokenRe.exec(body)) !== null) {
    tokens[match[1]] = match[2].toLowerCase();
  }
  return tokens;
}

function relativeLuminance(hex) {
  assert.match(hex, /^#[0-9a-f]{6}$/, `Invalid 6-digit hex color: ${hex}`);
  const channels = [1, 3, 5].map((idx) => {
    const srgb = Number.parseInt(hex.slice(idx, idx + 2), 16) / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(fg, bg) {
  const l1 = relativeLuminance(fg);
  const l2 = relativeLuminance(bg);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

describe("CSP & static security invariants", () => {
  it("has zero inline script bodies, zero on*= attributes, and zero style= attributes in src/index.html", () => {
    const { tags, withoutComments } = tokenizeHtmlTags(HTML);

    for (let i = 0; i < tags.length; i += 1) {
      const tag = tags[i];
      if (!tag.closing) {
        assert.equal(
          /(?:^|\s)on[a-z]+\s*=/i.test(tag.rawAttrs),
          false,
          `Inline event handler found on <${tag.name}>: ${tag.rawAttrs}`,
        );
        assert.equal(
          /(?:^|\s)style\s*=/i.test(tag.rawAttrs),
          false,
          `Inline style attribute found on <${tag.name}>: ${tag.rawAttrs}`,
        );
      }

      if (tag.name === "script" && !tag.closing && !tag.selfClosing) {
        assert.match(
          tag.rawAttrs,
          /(?:^|\s)src\s*=\s*["'][^"']+["']/i,
          `<script> tag must use external src attribute: ${tag.rawAttrs}`,
        );
        const closeTag = tags[i + 1];
        assert.ok(
          closeTag && closeTag.closing && closeTag.name === "script",
          "Expected immediate closing </script> tag",
        );
        const body = withoutComments.slice(tag.endIndex, closeTag.startIndex);
        assert.equal(
          body.trim(),
          "",
          `Inline <script> body must be empty, found: ${body}`,
        );
      }
    }
  });

  it("has zero dangerous DOM/eval sinks across all src/*.js files", () => {
    const jsFiles = fs
      .readdirSync(path.join(ROOT, "src"))
      .filter((f) => f.endsWith(".js"))
      .sort();
    assert.ok(jsFiles.length >= 5);

    const forbidden = [
      ["innerHTML", /\binnerHTML\b/],
      ["outerHTML", /\bouterHTML\b/],
      ["insertAdjacentHTML", /\binsertAdjacentHTML\b/],
      ["document.write", /\bdocument\.write\s*\(/],
      ["eval(", /\beval\s*\(/],
      ["new Function", /\bnew\s+Function\b/],
    ];

    for (const file of jsFiles) {
      const stripped = stripJsComments(read(`src/${file}`));
      for (const [label, re] of forbidden) {
        assert.equal(
          re.test(stripped),
          false,
          `Forbidden "${label}" found in src/${file}`,
        );
      }
    }
  });

  it("enforces strict csp, devCsp, and freezePrototype in tauri.conf.json", () => {
    const sec = TAURI_CONF.app?.security;
    assert.ok(sec, "Missing app.security in tauri.conf.json");
    assert.equal(sec.freezePrototype, true);

    for (const key of ["csp", "devCsp"]) {
      const policy = sec[key];
      assert.equal(typeof policy, "string", `${key} must be a string`);
      for (const requiredDirective of [
        "default-src 'none'",
        "script-src 'self'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'none'",
        "frame-ancestors 'none'",
      ]) {
        assert.ok(
          policy.includes(requiredDirective),
          `${key} missing "${requiredDirective}"`,
        );
      }
      assert.equal(policy.includes("'unsafe-inline'"), false, `${key} allows unsafe-inline`);
      assert.equal(policy.includes("'unsafe-eval'"), false, `${key} allows unsafe-eval`);
      assert.equal(/(^|\s)\*(\s|;|$)/.test(policy), false, `${key} allows wildcard *`);
    }
  });

  it("uses minimal capabilities without opener:default or global-shortcut", () => {
    const perms = CAPABILITIES.permissions;
    assert.ok(Array.isArray(perms) && perms.length > 0);
    for (const perm of perms) {
      const name = typeof perm === "string" ? perm : perm?.identifier || "";
      assert.equal(
        name.startsWith("opener:"),
        false,
        `Unexpected opener capability: ${name}`,
      );
      assert.equal(
        name.includes("global-shortcut"),
        false,
        `Unexpected global-shortcut capability: ${name}`,
      );
    }
  });

  it("keeps dead template SVGs deleted and snapread-mark.svg clean", () => {
    assert.equal(fs.existsSync(path.join(ROOT, "src/assets/javascript.svg")), false);
    assert.equal(fs.existsSync(path.join(ROOT, "src/assets/tauri.svg")), false);
    assert.equal(fs.existsSync(path.join(ROOT, "src/assets/snapread-mark.svg")), true);

    const mark = read("src/assets/snapread-mark.svg");
    assert.equal(/<script/i.test(mark), false);
    assert.equal(/\bon[a-z]+\s*=/i.test(mark), false);
  });
});

describe("HTML / CSS structural integrity & DOM ID wiring", () => {
  it("has balanced HTML tags in src/index.html", () => {
    const { tags } = tokenizeHtmlTags(HTML);
    const stack = [];
    for (const tag of tags) {
      if (tag.closing) {
        assert.ok(stack.length > 0, `Unexpected closing </${tag.name}>`);
        const open = stack.pop();
        assert.equal(
          open,
          tag.name,
          `Mismatched closing tag </${tag.name}> for open <${open}>`,
        );
      } else if (!tag.selfClosing && !VOID_TAGS.has(tag.name)) {
        stack.push(tag.name);
      }
    }
    assert.deepEqual(stack, [], `Unclosed HTML tags: ${stack.join(", ")}`);
  });

  it("has balanced braces and parentheses in src/styles.css", () => {
    const stripped = stripCssCommentsAndStrings(CSS);
    let braces = 0;
    let parens = 0;
    for (const ch of stripped) {
      if (ch === "{") braces += 1;
      else if (ch === "}") braces -= 1;
      else if (ch === "(") parens += 1;
      else if (ch === ")") parens -= 1;

      assert.ok(braces >= 0, "Extra closing '}' in src/styles.css");
      assert.ok(parens >= 0, "Extra closing ')' in src/styles.css");
    }
    assert.equal(braces, 0, "Unbalanced '{' / '}' in src/styles.css");
    assert.equal(parens, 0, "Unbalanced '(' / ')' in src/styles.css");
  });

  it("resolves every getElementById() target from src/main.js in src/index.html", () => {
    const htmlIds = new Set();
    const idAttrRe = /\bid="([^"]+)"/g;
    let match;
    while ((match = idAttrRe.exec(HTML)) !== null) {
      assert.equal(
        htmlIds.has(match[1]),
        false,
        `Duplicate id="${match[1]}" in src/index.html`,
      );
      htmlIds.add(match[1]);
    }

    const referencedIds = new Set();
    const directRe = /getElementById\(\s*["']([^"']+)["']\s*\)/g;
    while ((match = directRe.exec(MAIN_JS)) !== null) {
      referencedIds.add(match[1]);
    }

    // cacheDom() stores IDs in an array passed to document.getElementById(id)
    const cacheDomMatch = MAIN_JS.match(
      /function cacheDom\(\)\s*\{\s*const ids = \[([\s\S]*?)\];/,
    );
    assert.ok(cacheDomMatch, "Could not locate cacheDom() ids array in src/main.js");
    const entryRe = /["']([^"']+)["']/g;
    while ((match = entryRe.exec(cacheDomMatch[1])) !== null) {
      referencedIds.add(match[1]);
    }

    assert.ok(referencedIds.size >= 50, `Expected >= 50 DOM IDs, found ${referencedIds.size}`);
    const missing = [...referencedIds].filter((id) => !htmlIds.has(id));
    assert.deepEqual(
      missing,
      [],
      `IDs referenced by src/main.js missing from src/index.html: ${missing.join(", ")}`,
    );
  });
});

describe("Accessibility & WCAG 2.2 AA contrast", () => {
  it("contains required HTML and CSS accessibility invariants", () => {
    assert.match(HTML, /<html\b[^>]*\blang="en"/);
    assert.equal((HTML.match(/<h1\b/g) || []).length, 1, "Expected exactly one <h1>");
    assert.match(HTML, /role="tablist"/);
    assert.match(HTML, /role="alert"/);
    assert.match(HTML, /aria-live="polite"/);

    assert.match(CSS, /:focus-visible\s*\{/);
    assert.match(CSS, /prefers-reduced-motion\s*:\s*reduce/);
    assert.match(CSS, /forced-colors\s*:\s*active/);
    assert.match(CSS, /prefers-reduced-transparency\s*:\s*reduce/);
  });

  it("meets WCAG 2.2 AA contrast ratios for both light and dark themes", () => {
    const themes = [
      ["light", parseHexTokens(CSS, ':root[data-theme="light"]')],
      ["dark", parseHexTokens(CSS, ':root[data-theme="dark"]')],
    ];

    for (const [name, t] of themes) {
      const textPairs = [
        ["--text", "--surface"],
        ["--text", "--bg"],
        ["--text", "--surface-subtle"],
        ["--text-muted", "--surface"],
        ["--text-muted", "--bg"],
        ["--text-muted", "--surface-subtle"],
        ["--text-subtle", "--surface"],
        ["--text-subtle", "--bg"],
        ["--text-subtle", "--surface-subtle"],
        ["--accent-on", "--accent"],
        ["--accent-on", "--accent-hover"],
        ["--accent-on", "--accent-active"],
        ["--accent-ink", "--accent-soft"],
        ["--accent-ink", "--surface"],
        ["--danger-on", "--danger"],
        ["--danger-on", "--danger-hover"],
        ["--danger", "--danger-soft"],
        ["--danger", "--surface"],
        ["--warn", "--warn-soft"],
        ["--warn", "--surface"],
        ["--ok", "--ok-soft"],
        ["--ok", "--surface"],
        ["--kbd-ink", "--kbd-bg"],
      ];

      for (const [fg, bg] of textPairs) {
        assert.ok(t[fg], `${name} missing token ${fg}`);
        assert.ok(t[bg], `${name} missing token ${bg}`);
        const ratio = contrastRatio(t[fg], t[bg]);
        assert.ok(
          ratio >= 4.5,
          `${name} text contrast ${fg} (${t[fg]}) on ${bg} (${t[bg]}) = ${ratio.toFixed(2)}:1 < 4.5:1`,
        );
      }

      const borderPairs = [
        ["--border-strong", "--surface"],
        ["--border-strong", "--bg"],
        ["--border-strong", "--surface-subtle"],
        ["--accent-border", "--surface"],
        ["--accent-border", "--accent-soft"],
        ["--danger-border", "--surface"],
        ["--danger-border", "--danger-soft"],
        ["--warn-border", "--surface"],
        ["--warn-border", "--warn-soft"],
        ["--kbd-border", "--kbd-bg"],
        ["--focus-ring", "--surface"],
        ["--focus-ring", "--bg"],
      ];

      for (const [fg, bg] of borderPairs) {
        assert.ok(t[fg], `${name} missing token ${fg}`);
        assert.ok(t[bg], `${name} missing token ${bg}`);
        const ratio = contrastRatio(t[fg], t[bg]);
        assert.ok(
          ratio >= 3.0,
          `${name} UI contrast ${fg} (${t[fg]}) on ${bg} (${t[bg]}) = ${ratio.toFixed(2)}:1 < 3.0:1`,
        );
      }
    }
  });
});
