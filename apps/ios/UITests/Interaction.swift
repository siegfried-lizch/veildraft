import XCTest

final class Interaction: XCTestCase {
  @MainActor func testWork() throws {
    continueAfterFailure = false
    let app = XCUIApplication()
    app.launch()
    func tap(_ title: String) {
      let button = app.buttons[title].firstMatch
      XCTAssertTrue(button.waitForExistence(timeout: 20), title)
      button.tap()
    }
    func capture(_ page: String) {
      let shot = XCTAttachment(screenshot: app.screenshot())
      shot.name = page
      shot.lifetime = .keepAlways
      add(shot)
    }
    tap("设置")
    capture("设置")
    let settings = app.scrollViews.firstMatch
    XCTAssertEqual(settings.frame.maxX, app.frame.maxX, accuracy: 1)
    settings.swipeUp()
    capture("设置滚动")
    for title in ["隐私政策", "公开支持"] {
      let link = app.links[title].firstMatch
      XCTAssertTrue(link.waitForExistence(timeout: 5) && link.isHittable, title)
    }
    tap("使用边界")
    let sheet = try XCTUnwrap(app.scrollViews.allElementsBoundByIndex.last)
    // Floating sheets can be inset by the system. The toolbar has a 16 pt
    // content margin, and its trailing button must sit inside the scroll edge.
    let done = app.buttons["完成"].firstMatch
    XCTAssertEqual(sheet.frame.maxX - done.frame.maxX, 16, accuracy: 1)
    let policy = sheet.links["隐私政策"].firstMatch
    XCTAssertTrue(policy.waitForExistence(timeout: 5) && policy.isHittable)
    sheet.swipeUp()
    capture("弹窗滚动")
    tap("完成")
    tap("工作台")
    let editor = app.textViews.firstMatch
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.1)).tap()
    editor.typeText("13800138000")
    tap("开始识别")
    XCTAssertTrue(app.buttons["一键脱敏"].waitForExistence(timeout: 20))
    let choice = app.buttons["13800138000，当前替换"].firstMatch
    XCTAssertTrue(choice.waitForExistence(timeout: 5))
    XCTAssertGreaterThanOrEqual(choice.frame.height, 44)
    capture("核对")
    choice.tap()
    tap("13800138000，当前保留")
    XCTAssertTrue(choice.waitForExistence(timeout: 5))
    tap("一键脱敏")
    XCTAssertTrue(app.buttons["复制给 AI"].waitForExistence(timeout: 20))
    capture("完成")
    tap("系统分享")
    sleep(2)
    capture("分享菜单")
    let ext = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "素稿"))
      .firstMatch
    if !ext.waitForExistence(timeout: 4) {
      let more = app.buttons["更多"].firstMatch
      if more.exists { more.tap() }
    }
    XCTAssertTrue(ext.waitForExistence(timeout: 6))
    ext.tap()
    XCTAssertTrue(app.staticTexts["只存在这台手机里。打开素稿就会接着处理。"].waitForExistence(timeout: 8))
    let accept = app.buttons["好"].firstMatch
    let visible = expectation(for: NSPredicate(format: "hittable == true"), evaluatedWith: accept)
    wait(for: [visible], timeout: 5)
    XCTAssertGreaterThanOrEqual(accept.frame.height, 44)
    capture("转交")
    tap("好")
    tap("再脱敏一段")
    if !app.buttons["确认还原"].waitForExistence(timeout: 9) {
      let record = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "粘贴文字")).firstMatch
      XCTAssertTrue(record.waitForExistence(timeout: 5))
      record.tap()
    }
    tap("确认还原")
    XCTAssertTrue(app.buttons["安全复制原文"].waitForExistence(timeout: 10))
    XCTAssertTrue(
      app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "13800138000")).firstMatch
        .exists)
    capture("还原")
    tap("返回")
    tap("记录")
    XCTAssertTrue(app.buttons["导出还原钥匙"].firstMatch.waitForExistence(timeout: 10))
    capture("记录")
  }
}
