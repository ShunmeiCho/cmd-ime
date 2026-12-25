import CmdimeCore
import Foundation

/// Where the bubble goes, in AppKit screen coordinates (y grows upward). The origin
/// is always the bubble's bottom-leading corner; the anchor names the corner that
/// stays nearest the caret, which is the corner motion grows from.
public struct BubblePlacement: Equatable, Sendable {
    public enum Anchor: String, Codable, Sendable {
        /// The bubble sits above the caret.
        case bottomLeading
        /// The bubble was flipped below the caret.
        case topLeading
    }

    /// Accessibility rects use a top-left origin at the top-left corner of the PRIMARY display;
    /// AppKit uses a bottom-left origin at that display's bottom-left corner. Only the primary
    /// display's height converts between them, whichever display the rect is on.
    public static func appKitRect(fromAccessibility rect: Rect, primaryDisplayHeight: Double) -> Rect {
        Rect(Core.plain("layout.fromAccessibility", [
            "rect": rect.numbers, "primaryDisplayHeight": primaryDisplayHeight,
        ]))
    }

    public struct Rect: Equatable, Sendable {
        public var x: Double
        public var y: Double
        public var width: Double
        public var height: Double

        public init(x: Double, y: Double, width: Double, height: Double) {
            self.x = x
            self.y = y
            self.width = width
            self.height = height
        }

        fileprivate init(_ answer: PlainAnswer) {
            let fields = answer.fields
            self.init(x: fields["x"].number, y: fields["y"].number, width: fields["width"].number, height: fields["height"].number)
        }

        fileprivate var numbers: CoreNumbers {
            ["x": x, "y": y, "width": width, "height": height]
        }
    }

    /// The bubble appears this far right of the caret's centre and above its top.
    public static let caretOffsetX = LayoutTables.shared.caretOffsetX
    public static let caretOffsetY = LayoutTables.shared.caretOffsetY
    public static let screenMargin = LayoutTables.shared.screenMargin

    public let originX: Double
    public let originY: Double
    public let anchor: Anchor

    /// Without a caret the pointer stands in for it. Only the bubble is kept inside
    /// the visible frame; its shadow margin may hang over a screen edge.
    public static func resolve(
        caret: Rect?,
        pointerX: Double,
        pointerY: Double,
        bubbleWidth: Double,
        bubbleHeight: Double,
        visible: Rect
    ) -> BubblePlacement {
        let bubble: CoreNumbers = ["width": bubbleWidth, "height": bubbleHeight]
        let place = Core.plain("layout.place", [
            "caret": caret?.numbers, "pointerX": pointerX, "pointerY": pointerY,
            "bubble": bubble, "visible": visible.numbers,
        ]).fields
        return BubblePlacement(originX: place["x"].number, originY: place["y"].number, anchor: place["anchor"].word())
    }

    /// A re-trigger while the bubble is showing: the new size grows from the anchor
    /// corner of the old frame, then is kept inside the visible frame like a fresh one.
    public static func resized(
        from old: Rect,
        anchor: Anchor,
        width: Double,
        height: Double,
        visible: Rect
    ) -> Rect {
        let size: CoreNumbers = ["width": width, "height": height]
        return Rect(Core.plain("layout.resize", [
            "old": old.numbers, "anchor": anchor, "size": size, "visible": visible.numbers,
        ]))
    }
}

/// Where the caret is when an app gives no rect for the caret itself but does for the characters next to it
/// (many web fields answer an empty rect for a zero-length range). Accessibility rects throughout.
public enum CaretNeighbor {
    public enum Side: String, Codable, Sendable {
        /// The character before the caret: the caret is at its trailing edge.
        case before
        /// The character after the caret: the caret is at its leading edge.
        case after
    }

    public struct Candidate: Equatable, Sendable {
        public let location: Int
        public let side: Side
    }

    public struct Rect: Equatable, Sendable {
        public let x: Double, y: Double, width: Double, height: Double
        public init(x: Double, y: Double, width: Double, height: Double) {
            (self.x, self.y, self.width, self.height) = (x, y, width, height)
        }

        fileprivate init(_ answer: PlainAnswer) {
            let fields = answer.fields
            self.init(x: fields["x"].number, y: fields["y"].number, width: fields["width"].number, height: fields["height"].number)
        }

        fileprivate var numbers: CoreNumbers {
            ["x": x, "y": y, "width": width, "height": height]
        }
    }

    /// One neighbor as the app reported it: its rect and the character itself.
    public struct Neighbor: Equatable, Sendable {
        public let rect: Rect
        public let text: String?
        public init(rect: Rect, text: String?) { (self.rect, self.text) = (rect, text) }
    }

    /// The characters to ask about: before the caret (when there is one) and after it.
    public static func candidates(caretLocation: Int) -> [Candidate] {
        let locations = Core.plain("layout.caretCandidates", ["caret": caretLocation]).fields
        return [Side.before, .after].compactMap { side in
            locations.ifAny(side.rawValue).map { Candidate(location: $0.count, side: side) }
        }
    }

    /// A zero-width caret rect at the character's trailing or leading edge, as tall as the character.
    public static func caret(fromCharacter rect: Rect, side: Side) -> Rect {
        Rect(Core.plain("layout.caretBeside", ["rect": rect.numbers, "side": side]))
    }

    /// What asking about one side gave.
    public enum Lookup: Equatable, Sendable {
        case found(Neighbor)
        /// There is no character on that side (the start or the end of the text).
        case none
        /// The app did not answer, or the budget ran out: nothing is known about that side.
        case unknown

        fileprivate struct Written: Encodable {
            var kind: String
            var rect: CoreNumbers?
            var text: String?
        }

        fileprivate var written: Written {
            switch self {
            case let .found(neighbor): Written(kind: "found", rect: neighbor.rect.numbers, text: neighbor.text)
            case .none: Written(kind: "none")
            case .unknown: Written(kind: "unknown")
            }
        }
    }

    /// The caret from what the neighbors say, or nil when it cannot be told.
    public static func caret(before: Lookup, after: Lookup) -> Rect? {
        Core.ask("layout.caretBetween", ["before": before.written, "after": after.written], as: CoreNumbers?.self).map {
            Rect(x: $0["x"], y: $0["y"], width: $0["width"], height: $0["height"])
        }
    }

    /// A field taller than this is a multi-line editor: its leading edge says nothing about where the caret is.
    public static let maxFieldHeight = LayoutTables.shared.maximumFieldHeight

    /// A caret at the field's leading edge, centred on a line height; nil for a field too tall or empty in size.
    public static func caret(inField field: Rect) -> Rect? {
        Core.plain("layout.caretInField", ["field": field.numbers]).ifAny.map(Rect.init)
    }

    /// A rect taller than this is not one line of text.
    public static let maxLineBoxHeight = LayoutTables.shared.maximumLineHeight

    /// The caret from the bounds an editor gives for its selected text marker range while nothing is selected.
    /// Nil for an empty or taller-than-a-line rect.
    public static func caret(fromTextMarkerBounds bounds: Rect) -> Rect? {
        Core.plain("layout.caretFromMarker", ["bounds": bounds.numbers]).ifAny.map(Rect.init)
    }

    /// Text this long or shorter is read to tell whether it is blank.
    public static let blankCheckMaxLength = LayoutTables.shared.blankCheckMaximumLength

    /// Text with nothing visible in it: an empty Electron editor can report itself as one newline (Slack).
    public static func isBlank(_ text: String?) -> Bool {
        Core.ask("layout.isBlank", ["text": text])
    }
}
