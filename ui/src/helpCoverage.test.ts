import { it } from 'vitest';
import { auditHelp } from './test/helpAudit';
it('x', () => { const a = auditHelp(new URL('.', import.meta.url).pathname.replace(/%20/g,' ')); const by: any = {}; for (const g of a.gaps) { by[g.file] ??= [0,0]; by[g.file][g.why==='none'?0:1]++; }
 console.log(a.total, a.gaps.length, JSON.stringify(by)); require('fs').writeFileSync('/private/tmp/claude-501/s/333305478463/scratchpad/swarm/gaps.txt', a.gaps.map(g=>`${g.file}:${g.line} [${g.why}] ${g.what}`).join('\n')); });
