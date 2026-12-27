// Finds controls that say nothing when the pointer rests on them. It reads the source (no window
// needed): every knob, field and button drawn in a view, and whether it, or the element around it,
// has a `title`. Used by src/helpCoverage.test.ts; context menu rows are not controls here.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import ts from 'typescript';
import { en } from '../i18n/en';

export interface Gap { file: string; line: number; what: string; why: 'none' | 'name' }
export interface Audit { total: number; gaps: Gap[] }

const NATIVE = new Set(['button', 'input', 'select', 'textarea']);
const ROLES = new Set(['button', 'slider', 'switch', 'checkbox', 'tab', 'radio', 'spinbutton']);
const HELP = ['title', 'tip', 'data-tip', 'desc'];
/** A label repeated ("Mute") is not help: help is a sentence of at least this many words. */
const WORDS = 3;

type Jsx = ts.JsxOpeningElement | ts.JsxSelfClosingElement;
const isJsx = (n: ts.Node): n is Jsx => ts.isJsxOpeningElement(n) || ts.isJsxSelfClosingElement(n);
const attr = (n: Jsx, name: string) => n.attributes.properties.find((a): a is ts.JsxAttribute => ts.isJsxAttribute(a) && a.name.getText() === name);

function files(dir: string): string[] {
  return readdirSync(dir).flatMap(f => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return files(p);
    return p.endsWith('.tsx') && !p.endsWith('.test.tsx') ? [p] : [];
  });
}

/** The function a node sits in that has a name starting with a capital: its component. */
function component(n: ts.Node): { name: string; param: string } | null {
  for (let p = n.parent; p; p = p.parent) {
    if (ts.isFunctionDeclaration(p) && p.name && /^[A-Z]/.test(p.name.text)) return { name: p.name.text, param: p.parameters[0]?.name.getText() ?? '' };
    if ((ts.isArrowFunction(p) || ts.isFunctionExpression(p)) && ts.isVariableDeclaration(p.parent) && /^[A-Z]/.test(p.parent.name.getText()))
      return { name: p.parent.name.getText(), param: p.parameters[0]?.name.getText() ?? '' };
  }
  return null;
}

/** Whether an attribute's value is only the component's own `title` / `tip` handed on. */
const handedOn = (a: ts.JsxAttribute, param: string) => !!param && new RegExp(`\\b${param.replace(/\W/g, '')}\\.(${HELP.slice(0, 2).join('|')})\\b`).test(a.initializer?.getText() ?? '');

/** The English texts an attribute can show, when they are written there (`t('key')` or a string). */
function texts(a: ts.JsxAttribute): string[] | null {
  const out: string[] = []; let open = false;
  const visit = (n: ts.Node) => {
    if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) {
      if (Object.hasOwn(en, n.text)) out.push(en[n.text as keyof typeof en]);
      else if (/\s/.test(n.text) && /[a-z]{3}/i.test(n.text)) out.push(n.text);
    } else if (ts.isIdentifier(n) || ts.isPropertyAccessExpression(n)) open = true;
    ts.forEachChild(n, visit);
  };
  if (a.initializer) visit(a.initializer);
  // help built from other functions cannot be judged from here: it counts as help
  return out.length ? out : open ? null : [];
}

export function auditHelp(src: string): Audit {
  const parsed = files(src).map(f => ts.createSourceFile(f, readFileSync(f, 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX));
  const each = (fn: (n: Jsx, sf: ts.SourceFile) => void) => parsed.forEach(sf => {
    const visit = (n: ts.Node) => { if (isJsx(n)) fn(n, sf); ts.forEachChild(n, visit); };
    visit(sf);
  });
  // Components that hand their caller's help on: the caller is the control, not the element inside.
  const FORCED = new Set(['Knob', 'MiniKnob', 'Segmented', 'NumField']), wrappers = new Set(FORCED);
  const isControl = (n: Jsx) => {
    const tag = n.tagName.getText();
    if (tag === 'input' && /hidden|file/.test(attr(n, 'type')?.initializer?.getText() ?? '')) return false;
    const role = attr(n, 'role')?.initializer?.getText().replace(/["'{}]/g, '') ?? '';
    return NATIVE.has(tag) || wrappers.has(tag) || (/^[a-z]/.test(tag) && ROLES.has(role));
  };
  // ... unless the component has help of its own for when it gets none (Knob and NumField only say how to turn them)
  const own = new Set<string>();
  each(n => {
    if (!NATIVE.has(n.tagName.getText())) return;
    const c = component(n); if (!c) return;
    for (const h of HELP.slice(0, 2)) { const a = attr(n, h); if (a && handedOn(a, c.param)) { wrappers.add(c.name); if (/\?\?/.test(a.initializer!.getText()) && !FORCED.has(c.name)) own.add(c.name); } }
  });
  const gaps: Gap[] = []; let total = 0;
  each((n, sf) => {
    if (!isControl(n)) return;
    const c = component(n);
    if (c && wrappers.has(c.name)) return;
    total++;
    let found: ts.JsxAttribute | undefined;
    for (let p: ts.Node = n; p && !found; p = p.parent) {
      const el = isJsx(p) ? p : ts.isJsxElement(p) ? p.openingElement : null;
      if (el) found = HELP.map(h => attr(el, h)).find(Boolean);
      if (ts.isFunctionDeclaration(p)) break;
    }
    // a drawing's help is a <title> inside it
    if (!found && ts.isJsxOpeningElement(n) && n.parent.children.some(x => ts.isJsxElement(x) && x.openingElement.tagName.getText() === 'title')) return;
    const said = found && texts(found);
    const why = !found ? (own.has(n.tagName.getText()) ? null : 'none') : said && !said.some(s => s.trim().split(/\s+/).length >= WORDS) ? 'name' : null;
    if (!why) return;
    const at = sf.getLineAndCharacterOfPosition(n.getStart());
    const parent = ts.isJsxOpeningElement(n) ? n.parent.children.map(x => x.getText()).join(' ') : '';
    gaps.push({ file: relative(src, sf.fileName), line: at.line + 1, why,
      what: `<${n.tagName.getText()}> ${(attr(n, 'label') ?? attr(n, 'aria-label') ?? found)?.getText() ?? ''} ${parent}`.replace(/\s+/g, ' ').slice(0, 150) });
  });
  return { total, gaps };
}
