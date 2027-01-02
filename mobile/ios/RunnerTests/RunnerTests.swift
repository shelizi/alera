import Flutter
import UIKit
import XCTest

class RunnerTests: XCTestCase {

  private let permissionKeys = [
    "NSCameraUsageDescription",
    "NSLocalNetworkUsageDescription",
    "NSMicrophoneUsageDescription",
    "NSPhotoLibraryAddUsageDescription",
    "NSPhotoLibraryUsageDescription",
    "NSSpeechRecognitionUsageDescription",
  ]

  /// iOS ends an app that reaches for something without saying why.
  func testEveryPermissionIsExplained() {
    for key in permissionKeys {
      let text = Bundle.main.infoDictionary?[key] as? String
      XCTAssertFalse(text?.isEmpty ?? true, key)
    }
  }

  func testEveryPermissionIsExplainedInEveryLanguage() throws {
    for language in ["zh-Hant", "zh-Hans", "ja"] {
      let path = try XCTUnwrap(
        Bundle.main.path(
          forResource: "InfoPlist", ofType: "strings", inDirectory: nil,
          forLocalization: language
        ),
        language
      )
      let texts = try XCTUnwrap(NSDictionary(contentsOfFile: path), language)
      for key in permissionKeys {
        XCTAssertNotNil(texts[key], "\(language) \(key)")
      }
    }
  }
}
