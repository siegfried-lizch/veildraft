"""最小合成包，仅用于核心与 CLI 回归。"""
from pathlib import Path
from build import A, AUTHOR, C, NAME, NS, REL, finish, links, part, parts, types

P = NS + "presentationml/2006/main"
xmlns = f'xmlns:p="{P}" xmlns:a="{A}" xmlns:r="{REL}"'
links("ppt/_rels/presentation.xml.rels", ("slide", "slides/slide1.xml"),
      ("commentAuthors", "commentAuthors.xml"))
part("ppt/presentation.xml", "presentationml.presentation.main",
     f'<p:presentation {xmlns}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>')
links("ppt/slides/_rels/slide1.xml.rels", ("notesSlide", "../notesSlides/notesSlide1.xml"),
      ("comments", "../comments/comment1.xml"), ("chart", "../charts/chart1.xml"),
      ("image", "../media/image1.svg"), ("slide", "slide1.xml"))
rel = "ppt/slides/_rels/slide1.xml.rels"
parts[rel] = parts[rel].replace("</Relationships>", f'<Relationship Id="ext" Type="{REL}/hyperlink" Target="https://fixture.invalid/{NAME}" TargetMode="External"/></Relationships>')
runs = '<a:r><a:t>虚&#x6784;</a:t></a:r><a:r><a:rPr b="1"/><a:t>Q7样本</a:t></a:r>'
part("ppt/slides/slide1.xml", "presentationml.slide", f'''<p:sld {xmlns}><p:cSld><p:spTree>
<p:sp><p:txBody><a:bodyPr/><a:p><a:r><a:rPr><a:hlinkClick r:id="ext"/></a:rPr><a:t>合成&#38;</a:t></a:r>{runs}
<a:r><a:rPr><a:hlinkClick r:id="rId5" action="ppaction://hlinksldjump"/></a:rPr><a:t>后文</a:t></a:r></a:p></p:txBody></p:sp>
<p:graphicFrame><p:xfrm><a:off x="150" y="260"/><a:ext cx="3000" cy="4200"/></p:xfrm>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">
<a:tbl><a:tblGrid><a:gridCol w="3000"/></a:tblGrid><a:tr h="4200"><a:tc><a:txBody><a:bodyPr/><a:p>{runs}</a:p></a:txBody></a:tc></a:tr></a:tbl>
</a:graphicData></a:graphic></p:graphicFrame>
<p:pic><p:blipFill><a:blip r:embed="rId4"/></p:blipFill></p:pic></p:spTree></p:cSld><p:timing><p:tnLst/></p:timing></p:sld>''')
part("ppt/notesSlides/notesSlide1.xml", "presentationml.notesSlide",
     f'<p:notes {xmlns}><p:cSld><p:spTree><p:sp><p:txBody><a:p>{runs}</a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>')
part("ppt/comments/comment1.xml", "presentationml.comments",
     f'<p:cmLst {xmlns}><p:cm authorId="0" idx="1"><p:pos x="10" y="15"/><p:text>{NAME}</p:text></p:cm></p:cmLst>')
part("ppt/commentAuthors.xml", "presentationml.commentAuthors",
     f'<p:cmAuthorLst {xmlns}><p:cmAuthor id="0" name="{AUTHOR}" initials="XX" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>')
part("ppt/charts/chart1.xml", "drawingml.chart", f'''<c:chartSpace xmlns:c="{C}"><c:chart><c:plotArea>
<c:barChart><c:ser><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>{NAME}</c:v></c:pt></c:strCache></c:strRef></c:cat>
<c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>8844</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart>
</c:plotArea></c:chart></c:chartSpace>''')
part("ppt/theme/theme1.xml", "theme", f'<a:theme xmlns:a="{A}" name="合成主题"/>')
part("ppt/slideMasters/slideMaster1.xml", "presentationml.slideMaster", f'<p:sldMaster {xmlns}/>')
part("ppt/slideLayouts/slideLayout1.xml", "presentationml.slideLayout", f'<p:sldLayout {xmlns}/>')
part("ppt/media/image1.svg", None, '<svg xmlns="http://www.w3.org/2000/svg"><circle cx="4" cy="4" r="3"/></svg>')
types["ppt/media/image1.svg"] = "image/svg+xml"
finish("pptx", "ppt/presentation.xml")
Path(__file__).with_name("synthetic.csv").write_bytes(
    f'主体,收入（万元）,注册资本（元）,序号,备注\r\n{NAME},"1,234.50",8327.00,77,"合成,含""引号""\r\n第二行"\r\n'.encode("utf-8-sig"))
