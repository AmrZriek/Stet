"""Caret shape/color study, preserving the first round and updating the open page."""
from pathlib import Path
import ast
import html
import json

ROOT = Path(__file__).resolve().parent
SHAPES = [
    ('Refined caret', 'caret-classic', 'The continuity option. A clean caret above a solid baseline.', [[(36,140),(128,36),(220,140),(180,140),(128,80),(76,140)],[(56,180),(200,180),(200,208),(56,208)]]),
    ('Split baseline', 'caret-split', 'Recommended. The central opening aligns with the insertion point.', [[(36,140),(128,36),(220,140),(180,140),(128,80),(76,140)],[(48,180),(112,180),(112,208),(48,208)],[(144,180),(208,180),(208,208),(144,208)]]),
    ('Notched baseline', 'caret-notch', 'A quieter alternative: a small caret-shaped cut within the baseline.', [[(44,140),(128,36),(212,140),(176,140),(128,81),(80,140)],[(48,180),(110,180),(128,198),(146,180),(208,180),(208,212),(48,212)]]),
]

def svg(name, polygons, color='currentColor'):
    paths=''.join('<polygon points="'+ ' '.join(f'{x},{y}' for x,y in poly)+'"/>' for poly in polygons)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" role="img"><title>{html.escape(name)}</title><g fill="{color}">{paths}</g></svg>'

for name,slug,note,polys in SHAPES:
    for suffix,color in [('blue','#abc4dc'),('white','#e8edf2'),('black','#20262d')]:
        (ROOT/f'{slug}-{suffix}.svg').write_text(svg(name,polys,color),encoding='utf-8')

tree=ast.parse((ROOT/'build_samples.py').read_text(encoding='utf-8'))
template=next(ast.literal_eval(n.value) for n in tree.body if isinstance(n,ast.Assign) and any(isinstance(t,ast.Name) and t.id=='page' for t in n.targets) and isinstance(n.value,ast.Constant))
cards=[]
for i,(name,slug,note,polys) in enumerate(SHAPES):
    cards.append(f'<button class="concept{" active" if i==1 else ""}" data-index="{i}" aria-pressed="{str(i==1).lower()}"><span class="large">{svg(name,polys,"#20262d")}</span><span class="sizes">'+''.join(f'<span style="width:{s}px;height:{s}px">{svg(name,polys,"#20262d")}</span>' for s in [64,32,16])+f'<small>64 / 32 / 16 px</small></span><span class="name">{name}</span><span class="note">{note}</span><span class="choice">{"Recommended starting point" if i==1 else "Compare in the workbench"}</span></button>')

palette='''<div class="palette" role="group" aria-label="Logo color"><span>Logo color</span><button data-color="blue" aria-pressed="true">Muted blue</button><button data-color="white" aria-pressed="false">Off-white</button></div>'''
extra='''<style>.palette{display:flex;align-items:center;gap:10px;flex-wrap:wrap;margin:0 0 24px}.palette span{font-size:14px;margin-right:8px}.palette button{font:inherit;background:transparent;color:#29333d;border:1px solid #9ba5b0;padding:8px 14px;cursor:pointer}.palette button[aria-pressed="true"]{background:#d6e1eb;border-color:#6d8398}.palette button:focus-visible{outline:3px solid #517395;outline-offset:3px}.app-mark{color:#abc4dc}.app.light .app-mark{color:#3e6589}.app[data-color="white"] .app-mark{color:#e8edf2}.app.light[data-color="white"] .app-mark{color:#29343f}.choice{color:#3e5b75}.concept.active{background:#e0e6ec}.concept:hover{background:#e8ecf0}.concept:focus-visible,.theme:focus-visible{outline-color:#517395}.app{--base:#10151c;--surface:#1b232d;--rule:#384451;--foreground:#e8edf2;--secondary:#b4beca}.app.light{--base:#f5f7fa;--surface:#e6ecf2;--rule:#b8c4d0;--foreground:#263440;--secondary:#526170}.action.primary{background:#dce5ee;color:#182430;border-color:#dce5ee}.brand{font-family:"Segoe UI",sans-serif;font-size:23px;letter-spacing:-.02em}.app-header{gap:10px}.app-mark{width:28px;height:28px}@media(max-width:760px){.gallery{grid-template-columns:1fr}.concept+.concept{border-left:0}.note{min-height:0}}::selection{background:#abc4dc;color:#10151c}</style>'''
template=template.replace('A quieter mark.<br>A sharper Stet.','The caret, reconsidered.').replace('Six logo directions for the v2 proofreader’s workbench. Warm amber, charcoal and clear editorial forms. Select a mark to try it in the interface study below.','Three refinements of Stet’s insertion mark, matched to cool blue and gray surfaces. Select a shape, then compare muted blue and off-white in the workbench.').replace('Margin S in context','Split baseline in context').replace('<section class="context">','<section class="context">'+palette).replace('</style><main>','</style>'+extra+'<main>').replace('CARDS',''.join(cards)).replace('MARK',svg(SHAPES[1][0],SHAPES[1][3])).replace('DATA',json.dumps([{'name':n,'svg':svg(n,p)} for n,s,no,p in SHAPES])).replace('11px','12px')
template=template.replace('The proposal gives the text more room, uses an editorial reading face, and concentrates emphasis on the final action. Configuring a model belongs in a separate setup view after initial configuration; this study does not implement that behavior.','Muted blue identifies Stet; the off-white primary action keeps the emphasis on the review. Red and green remain reserved for corrections. In the light preview, logo colors darken for contrast. This is an interface study with illustrative text, not a connected correction session.')
template=template.replace('Warm amber','Muted blue').replace('const concepts=','document.querySelectorAll(".palette button").forEach(b=>b.addEventListener("click",()=>{document.getElementById("app").dataset.color=b.dataset.color;document.querySelectorAll(".palette button").forEach(x=>x.setAttribute("aria-pressed",String(x===b)))}));const concepts=')
template=template.replace('The name treatment uses Georgia as a provisional study; a final wordmark would need a separate typography pass.','The name treatment uses the app’s Segoe UI font; custom wordmark lettering remains a separate refinement.')
template=template.replace('--paper:#f4f1e9','--paper:#f0f3f6').replace('--ink:#20211f','--ink:#20262d').replace('--muted:#62635e','--muted:#596571').replace('--line:#c9c7bf','--line:#c4ccd4')
old=ROOT/'index.html'
if not (ROOT/'round-1.html').exists():
    (ROOT/'round-1.html').write_text(old.read_text(encoding='utf-8'),encoding='utf-8')
(ROOT/'caret-study.html').write_text(template,encoding='utf-8')
old.write_text(template,encoding='utf-8')

# Render a standalone board using native SVG rasterization, without browser automation.
board=['<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="1000" viewBox="0 0 1440 1000"><rect width="1440" height="1000" fill="#f0f3f6"/>']
def text(x,y,t,size=18,color='#263440',weight='normal'):
    board.append(f'<text x="{x}" y="{y}" font-family="sans-serif" font-size="{size}" fill="{color}" font-weight="{weight}">{html.escape(t)}</text>')
text(48,60,'Stet · caret refinements',32)
text(48,91,'Cool gray surfaces. Muted blue identity. Off-white primary action.',18,'#596571')
for i,(name,slug,note,polys) in enumerate(SHAPES):
    x=48+i*456
    board.append(f'<rect x="{x}" y="120" width="432" height="280" fill="{"#e0e6ec" if i==1 else "#f0f3f6"}"/>')
    board.append(f'<svg x="{x+156}" y="138" width="120" height="120" viewBox="0 0 256 256">'+svg(name,polys,'#263440').split('<g')[1].join(['<g','']) .split('</svg>')[0]+'</svg>')
    text(x+20,294,name,23,weight='bold')
    text(x+20,323,'Recommended' if i==1 else 'Alternative',16,'#526e87')
    for j,size in enumerate([32,16]):
        board.append(f'<svg x="{x+20+j*70}" y="345" width="{size}" height="{size}" viewBox="0 0 256 256">'+svg(name,polys,'#263440').split('<g')[1].join(['<g','']).split('</svg>')[0]+'</svg>')
text(48,442,'Split baseline in the workbench',24)
board.append('<rect x="48" y="468" width="1344" height="480" fill="#10151c"/><rect x="48" y="468" width="1344" height="64" fill="#1b232d"/>')
mark=svg(SHAPES[1][0],SHAPES[1][3],'#abc4dc')
board.append('<svg x="72" y="483" width="32" height="32" viewBox="0 0 256 256">'+mark.split('<g')[1].join(['<g','']).split('</svg>')[0]+'</svg>')
text(116,510,'Stet',24,'#e8edf2','bold')
text(1130,507,'Illustrative preview',15,'#b4beca')
text(80,580,'Review your changes',20,'#e8edf2','bold')
text(80,644,'The algorithm performance is great, but we need to fix the',24,'#e8edf2')
text(80,686,'memory leak before release.',24,'#e8edf2')
text(80,744,'Please confirm when the issue is resolved.',24,'#e8edf2')
text(80,819,'Your source stays in place until you replace it.',16,'#b4beca')
board.append('<rect x="48" y="854" width="1344" height="94" fill="#1b232d"/><rect x="1020" y="879" width="152" height="43" fill="#1b232d" stroke="#384451"/><rect x="1188" y="879" width="180" height="43" fill="#dce5ee"/>')
text(80,906,'Example text · no editor connected',15,'#b4beca')
text(1036,906,'Copy corrected',16,'#e8edf2')
text(1208,906,'Replace selection',16,'#182430')
text(48,980,'Shape and palette study. The installed app has not been replaced.',16,'#596571')
board.append('</svg>')
board_svg=''.join(board)
import re
# MuPDF ignores positioning of nested SVG roots; explicit transforms render consistently.
board_svg=re.sub(r'<svg x="([\d.]+)" y="([\d.]+)" width="([\d.]+)" height="[\d.]+" viewBox="0 0 256 256">(.*?)</svg>',lambda m:f'<g transform="translate({m[1]} {m[2]}) scale({float(m[3])/256})">{m[4]}</g>',board_svg)
(ROOT/'caret-refinements-board.svg').write_text(board_svg,encoding='utf-8')
import fitz
doc=fitz.open(stream=board_svg.encode(),filetype='svg')
pdf=fitz.open('pdf',doc.convert_to_pdf())
pdf[0].get_pixmap().save(str(ROOT/'caret-refinements-board.png'))
print('Updated index.html; saved caret-study.html, nine SVG variants and native-rendered board.')
