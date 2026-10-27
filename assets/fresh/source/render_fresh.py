from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
S = 2
W, H = 1920, 1080
PAPER = '#0a0b0d'
INK = '#f0f1f3'
SUB = '#c7cbd1'
RED = '#ee9b91'
GREEN = '#a8d5a2'
RULE = '#383e46'
PANEL = '#1a1b1b'
AMBER = '#e0ad78'
FONTS = Path('C:/Windows/Fonts')

def font(name, size):
    return ImageFont.truetype(str(FONTS / name), size * S)

SERIF = 'georgia.ttf'
SANS = 'segoeui.ttf'
SANS_BOLD = 'segoeuib.ttf'
ITALIC = 'georgiai.ttf'

def xy(v):
    return tuple(int(n*S) for n in v)

def text(d, pos, value, face, size, fill=INK, **kwargs):
    d.text(xy(pos), value, font=font(face,size), fill=fill, **kwargs)

def line(d, coords, fill=RULE, width=1):
    d.line(xy(coords), fill=fill, width=width*S)

def underline_word(d, x, y, prefix, word, fill):
    f = font(SERIF, 46)
    start = x + f.getlength(prefix) / S
    end = start + f.getlength(word) / S
    line(d, (start, y, end, y), fill, 3)

def mark(im, d, x=96, y=65):
    # Transparent raster of crates/stet-desktop/web/stet-lockup.svg.
    with Image.open(ROOT / 'source' / 'stet-lockup.png') as source:
        logo = source.convert('RGBA').resize((180*S, 48*S), Image.Resampling.LANCZOS)
    im.paste(logo, (x*S,y*S), logo)
    text(d,(x+200,y+8),'2',SANS,18,SUB)

def make_canvas():
    im=Image.new('RGB',(W*S,H*S),PAPER)
    d=ImageDraw.Draw(im)
    mark(im,d)
    text(d,(1464,76),'LOCAL WRITING FOR WINDOWS',SANS_BOLD,15,SUB)
    line(d,(96,135,1824,135))
    return im,d

def export(im,name):
    ROOT.mkdir(parents=True,exist_ok=True)
    im.resize((W,H),Image.Resampling.LANCZOS).save(ROOT/name,optimize=True)

def draw_before_after():
    im,d=make_canvas()
    text(d,(91,166),'See the edit.',SERIF,88)
    text(d,(98,290),'Review the changes and decide what stays.',SANS,29,SUB)
    text(d,(98,384),'ORIGINAL',SANS_BOLD,18,RED)
    text(d,(1048,384),'CORRECTED',SANS_BOLD,18,GREEN)
    line(d,(98,426,871,426),INK,2)
    line(d,(1048,426,1822,426),INK,2)
    text(d,(96,468),'I recieved teh package',SERIF,46)
    text(d,(96,542),'yesterday. The report are',SERIF,46)
    text(d,(96,616),'ready for review.',SERIF,46)
    text(d,(1046,468),'I received the package',SERIF,46)
    text(d,(1046,542),'yesterday. The report is',SERIF,46)
    text(d,(1046,616),'ready for review.',SERIF,46)
    # Editorial annotations are positioned under changed words, not fake app UI.
    underline_word(d, 96, 528, 'I ', 'recieved', RED)
    underline_word(d, 96, 528, 'I recieved ', 'teh', RED)
    underline_word(d, 96, 602, 'yesterday. The report ', 'are', RED)
    underline_word(d, 1046, 528, 'I ', 'received', GREEN)
    underline_word(d, 1046, 528, 'I received ', 'the', GREEN)
    underline_word(d, 1046, 602, 'yesterday. The report ', 'is', GREEN)
    line(d,(95,798,1824,798),INK,2)
    text(d,(98,832),'Review in context.',SERIF,36)
    text(d,(607,834),'Keep an original word, edit a suggestion, or copy the result.',SANS,25,SUB)
    text(d,(98,979),'REAL CORRECTION',SANS_BOLD,15,SUB)
    text(d,(1514,977),'STET 2   /   REVIEW',SANS_BOLD,15,SUB)
    export(im,'stet-v2-before-after.png')

def draw_modes():
    im,d=make_canvas()
    text(d,(91,166),'Choose the level',SERIF,78)
    text(d,(91,257),'of change.',SERIF,78)
    text(d,(97,399),'A different task for each kind of draft.',SANS,29,SUB)
    line(d,(98,475,742,475),INK,2)
    text(d,(98,517),'YOUR INSTRUCTIONS',SANS_BOLD,17,AMBER)
    text(d,(98,565),'Edit built-in prompts or add',SANS,30)
    text(d,(98,611),'your own strength or template.',SANS,30)
    x=860
    line(d,(x,181,1823,181),INK,2)
    for yy,title,desc in [
       (215,'Spelling Only','Fix spelling and obvious typing errors.'),
       (383,'Full Correction','Fix grammar, punctuation, and word use.'),
       (551,'Rewrite & Polish','Improve clarity and flow.')]:
        text(d,(x,yy),title,SERIF,43)
        text(d,(x,yy+66),desc,SANS,26,SUB)
        line(d,(x,yy+142,1823,yy+142),RULE,1)
    line(d,(98,817,1824,817),INK,2)
    text(d,(98,855),'TEMPLATES',SANS_BOLD,17,SUB)
    text(d,(98,909),'Dictation Cleanup',SANS,24)
    text(d,(507,909),'Notes from Prose',SANS,24)
    text(d,(913,909),'Edit Existing Notes',SANS,24)
    text(d,(1351,909),'Professional Tone',SANS,24)
    export(im,'stet-v2-writing-modes.png')

def draw_hero():
    # This is the complete native window from a verified local-model run.
    screenshot = ROOT.parent / 'screenshots' / 'review-complete.jpg'
    with Image.open(screenshot) as source:
        source.load()
        if source.size != (760, 560):
            raise ValueError('Unexpected screenshot dimensions')
        capture = source.convert('RGB')

    im,d=make_canvas()
    text(d,(91,207),'Review every',SERIF,70)
    text(d,(91,294),'change.',SERIF,70)
    text(d,(98,438),'Correct selected text with a local model.',SANS,27,SUB)
    text(d,(98,484),'Keep control of what goes back.',SANS,27,SUB)
    line(d,(98,570,655,570),RULE,1)
    text(d,(98,604),'A real correction in Stet.',SANS,22,SUB)
    text(d,(98,641),'Windows 10 and 11',SANS,22,SUB)

    # Scale the real capture as a single image; no interface is redrawn or altered.
    x,y,width=738,168,1082
    height=round(width*capture.height/capture.width)
    image=capture.resize((width*S,height*S),Image.Resampling.LANCZOS)
    im.paste(image,(x*S,y*S))
    d=ImageDraw.Draw(im)
    d.rectangle(xy((x,y,x+width,y+height)),outline=RULE,width=1*S)
    line(d,(98,1000,1824,1000),RULE,1)
    text(d,(98,1017),'STET 2  /  LOCAL WRITING FOR WINDOWS',SANS_BOLD,15,SUB)
    export(im,'stet-v2-hero.png')

if __name__=='__main__':
    draw_before_after()
    draw_modes()
    draw_hero()
