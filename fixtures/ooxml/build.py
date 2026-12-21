"""仅从合成常量新建夹具，不读取或重写用户文档。"""
from pathlib import Path
from xml.etree import ElementTree
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

NS = "http://schemas.openxmlformats.org/"
REL = NS + "officeDocument/2006/relationships"
W = NS + "wordprocessingml/2006/main"
S = NS + "spreadsheetml/2006/main"
C = NS + "drawingml/2006/chart"
A = NS + "drawingml/2006/main"
X = NS + "drawingml/2006/spreadsheetDrawing"
NAME = "虚构Q7样本"
AUTHOR = "审阅甲零"
MIME = "application/vnd.openxmlformats-officedocument."
parts = {}
types = {}


def part(path, kind, xml):
    ElementTree.fromstring(xml)
    parts[path] = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n' + xml
    if kind:
        types[path] = MIME + kind + "+xml"


def links(path, *pairs):
    body = ""
    for i, (kind, target) in enumerate(pairs, 1):
        base = REL if kind != "metadata/core-properties" else NS + "package/2006/relationships"
        body += f'<Relationship Id="rId{i}" Type="{base}/{kind}" Target="{target}"/>'
    part(path, None, f'<Relationships xmlns="{NS}package/2006/relationships">{body}</Relationships>')


def finish(ext, main):
    links("_rels/.rels", ("officeDocument", main), ("metadata/core-properties", "docProps/core.xml"),
          ("extended-properties", "docProps/app.xml"), ("custom-properties", "docProps/custom.xml"))
    part("docProps/core.xml", None, f'''<cp:coreProperties xmlns:cp="{NS}package/2006/metadata/core-properties"
      xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator>{AUTHOR}</dc:creator></cp:coreProperties>''')
    types["docProps/core.xml"] = "application/vnd.openxmlformats-package.core-properties+xml"
    part("docProps/app.xml", "extended-properties",
         f'<Properties xmlns="{NS}officeDocument/2006/extended-properties"><Company>{NAME}</Company></Properties>')
    part("docProps/custom.xml", "custom-properties",
         f'''<Properties xmlns="{NS}officeDocument/2006/custom-properties" xmlns:vt="{NS}officeDocument/2006/docPropsVTypes">
         <property fmtid="{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}" pid="2" name="标记"><vt:lpwstr>{NAME}</vt:lpwstr></property></Properties>''')
    entries = "".join(f'<Override PartName="/{p}" ContentType="{t}"/>' for p, t in types.items())
    part("[Content_Types].xml", None, f'''<Types xmlns="{NS}package/2006/content-types">
      <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
      <Default Extension="xml" ContentType="application/xml"/>{entries}</Types>''')
    with ZipFile(Path(__file__).with_name("synthetic." + ext), "w") as out:
        for path, xml in sorted(parts.items()):
            out.writestr(ZipInfo(path), xml.encode(), compress_type=ZIP_DEFLATED)
    parts.clear()
    types.clear()


def paragraph(label):
    return f'<w:p><w:r><w:t>{label}·{NAME}</w:t></w:r></w:p>'


def word():
    links("word/_rels/document.xml.rels", ("header", "header1.xml"), ("footer", "footer1.xml"),
          ("comments", "comments.xml"))
    for kind, tag in [("header", "hdr"), ("footer", "ftr")]:
        part(f"word/{kind}1.xml", "wordprocessingml." + kind,
             f'<w:{tag} xmlns:w="{W}">{paragraph(kind)}</w:{tag}>')
    part("word/comments.xml", "wordprocessingml.comments", f'''<w:comments xmlns:w="{W}">
      <w:comment w:id="0" w:author="{AUTHOR}">{paragraph("批注")}</w:comment></w:comments>''')
    part("word/document.xml", "wordprocessingml.document.main", f'''<w:document xmlns:w="{W}" xmlns:r="{REL}">
    <w:body><w:p><w:commentRangeStart w:id="0"/>
      <w:r><w:rPr><w:b/></w:rPr><w:t>条款&amp;虚构</w:t></w:r>
      <w:r><w:t>Q7</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>样本。</w:t></w:r>
      <w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p>
    <w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3600"/></w:tblGrid>
      <w:tr><w:tc><w:tcPr><w:tcW w:w="3600" w:type="dxa"/></w:tcPr>{paragraph("表内")}</w:tc></w:tr></w:tbl>
    <w:p><w:del w:id="1" w:author="{AUTHOR}"><w:r><w:delText>旧{NAME}</w:delText></w:r></w:del>
    <w:ins w:id="2" w:author="{AUTHOR}"><w:r><w:t>新{NAME}</w:t></w:r></w:ins>
    <w:r><w:rPr><w:vanish/></w:rPr><w:t>隐藏{NAME}</w:t></w:r></w:p>
    <w:sectPr><w:headerReference w:type="default" r:id="rId1"/>
    <w:footerReference w:type="default" r:id="rId2"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>''')
    finish("docx", "word/document.xml")


def chart():
    links("xl/drawings/_rels/drawing1.xml.rels", ("chart", "../charts/chart1.xml"))
    part("xl/drawings/drawing1.xml", "drawing", f'''<xdr:wsDr xmlns:xdr="{X}" xmlns:a="{A}">
    <xdr:twoCellAnchor><xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
    <xdr:to><xdr:col>13</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
    <xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="数量图"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>
    <xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm>
    <a:graphic><a:graphicData uri="{C}"><c:chart xmlns:c="{C}" xmlns:r="{REL}" r:id="rId1"/></a:graphicData></a:graphic>
    </xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>''')
    part("xl/charts/chart1.xml", "drawingml.chart", f'''<c:chartSpace xmlns:c="{C}"><c:chart><c:plotArea>
    <c:layout/><c:pieChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/>
    <c:pt idx="0"><c:v>{NAME}</c:v></c:pt><c:pt idx="1"><c:v>对照</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="2"/>
    <c:pt idx="0"><c:v>73129</c:v></c:pt><c:pt idx="1"><c:v>3</c:v></c:pt></c:numCache></c:numRef></c:val>
    </c:ser></c:pieChart></c:plotArea></c:chart></c:chartSpace>''')


def pivot():
    links("xl/pivotTables/_rels/pivotTable1.xml.rels", ("pivotCacheDefinition", "../pivotCache/pivotCacheDefinition1.xml"))
    links("xl/pivotCache/_rels/pivotCacheDefinition1.xml.rels", ("pivotCacheRecords", "pivotCacheRecords1.xml"))
    part("xl/pivotCache/pivotCacheDefinition1.xml", "spreadsheetml.pivotCacheDefinition",
         f'''<pivotCacheDefinition xmlns="{S}" xmlns:r="{REL}" r:id="rId1" recordCount="2" createdVersion="6" refreshedVersion="6">
    <cacheSource type="worksheet"><worksheetSource ref="A1:B3" sheet="Sheet1"/></cacheSource>
    <cacheFields count="2"><cacheField name="类别"><sharedItems count="2"><s v="{NAME}"/><s v="对照"/></sharedItems></cacheField>
    <cacheField name="数量"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1"
      containsInteger="1" minValue="3" maxValue="73129"/></cacheField></cacheFields></pivotCacheDefinition>''')
    part("xl/pivotCache/pivotCacheRecords1.xml", "spreadsheetml.pivotCacheRecords",
         f'<pivotCacheRecords xmlns="{S}" count="2"><r><x v="0"/><n v="73129"/></r><r><x v="1"/><n v="3"/></r></pivotCacheRecords>')
    part("xl/pivotTables/pivotTable1.xml", "spreadsheetml.pivotTable",
         f'''<pivotTableDefinition xmlns="{S}" name="Pivot1" cacheId="1" dataCaption="值" createdVersion="6"
         updatedVersion="6" rowGrandTotals="0" colGrandTotals="0">
    <location ref="D1:E3" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/>
    <pivotFields count="2"><pivotField axis="axisRow" showAll="0"><items count="3"><item x="0"/><item x="1"/><item t="default"/></items></pivotField>
    <pivotField dataField="1" showAll="0"/></pivotFields>
    <rowFields count="1"><field x="0"/></rowFields><rowItems count="2"><i><x/></i><i><x v="1"/></i></rowItems>
    <colItems count="1"><i><x/></i></colItems><dataFields count="1"><dataField name="求和项:数量" fld="1" subtotal="sum"/></dataFields>
    </pivotTableDefinition>''')


FORMULAS = [
    "SUM(Sheet1!B2:B3)", "NPV(0.1,Sheet1!C3:C4)+Sheet1!C2", "IRR(Sheet1!C2:C4)",
    "XNPV(0.1,Sheet1!C2:C4,Sheet1!D2:D4)", "XIRR(Sheet1!C2:C4,Sheet1!D2:D4)",
    "PMT(0.05,10,100)", "PV(0.05,10,-10)", "FV(0.05,10,-10)", "RATE(10,-15,100)",
    "NPER(0.05,-15,100)", "MIRR(Sheet1!C2:C4,0.05,0.1)", "IPMT(0.05,1,10,100)", "PPMT(0.05,1,10,100)",
]


def excel():
    links("xl/_rels/workbook.xml.rels", ("worksheet", "worksheets/sheet1.xml"), ("worksheet", "worksheets/sheet2.xml"),
          ("sharedStrings", "sharedStrings.xml"), ("pivotCacheDefinition", "pivotCache/pivotCacheDefinition1.xml"))
    links("xl/worksheets/_rels/sheet2.xml.rels", ("drawing", "../drawings/drawing1.xml"), ("pivotTable", "../pivotTables/pivotTable1.xml"))
    part("xl/workbook.xml", "spreadsheetml.sheet.main", f'''<workbook xmlns="{S}" xmlns:r="{REL}">
      <bookViews><workbookView activeTab="1"/></bookViews><sheets><sheet name="Sheet1" sheetId="1" state="hidden" r:id="rId1"/><sheet name="Sheet2" sheetId="2" r:id="rId2"/></sheets>
      <calcPr calcId="191029" calcMode="auto" fullCalcOnLoad="0"/>
      <pivotCaches><pivotCache cacheId="1" r:id="rId4"/></pivotCaches></workbook>''')
    part("xl/sharedStrings.xml", "spreadsheetml.sharedStrings",
         f'<sst xmlns="{S}" count="2" uniqueCount="1"><si><t>{NAME}</t></si></sst>')
    part("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet", f'''<worksheet xmlns="{S}"><sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>类别</t></is></c><c r="B1" t="inlineStr"><is><t>数量</t></is></c></row>
    <row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2"><v>73129</v></c><c r="C2"><v>-100</v></c><c r="D2"><v>44927</v></c></row>
    <row r="3"><c r="A3" t="inlineStr"><is><t>对照</t></is></c><c r="B3"><v>3</v></c><c r="C3"><v>60</v></c><c r="D3"><v>45292</v></c></row>
    <row r="4"><c r="C4"><v>60</v></c><c r="D4"><v>45658</v></c></row></sheetData></worksheet>''')
    rows = ""
    for i, formula in enumerate(FORMULAS, 2):
        extra = {2: '<c r="D2" t="s"><v>0</v></c><c r="E2"><v>73129</v></c>',
                 3: '<c r="D3" t="inlineStr"><is><t>对照</t></is></c><c r="E3"><v>3</v></c>'}.get(i, "")
        rows += (f'<row r="{i}"><c r="A{i}" t="inlineStr"><is><t>{formula.split("(")[0]}</t></is></c>'
                 f'<c r="B{i}"><f>{formula}</f><v>73132</v></c>{extra}</row>\n')
    part("xl/worksheets/sheet2.xml", "spreadsheetml.worksheet", f'''<worksheet xmlns="{S}" xmlns:r="{REL}"><sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>试算·{NAME}</t></is></c>
    <c r="D1" t="inlineStr"><is><t>类别</t></is></c><c r="E1" t="inlineStr"><is><t>求和项:数量</t></is></c></row>
    {rows}</sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells><drawing r:id="rId1"/></worksheet>''')
    chart()
    pivot()
    finish("xlsx", "xl/workbook.xml")


if __name__ == "__main__":
    word()
    excel()
