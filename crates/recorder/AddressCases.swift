// 规则, written by hand: the host a page address or a typed domain gives (WebsiteHost) and the
// machine a Herdr window title names (HerdrSurface, HerdrRemote). These feed the rules; the core splits nothing
// itself, so each address goes in as the scheme and host Swift's URL(string:) gives.

import Foundation
@testable import KeyboardSwitcherCore

enum AddressCases {
    static func record(_ recording: Recording) {
        hosts(recording)
        domains(recording)
        titles(recording)
        machines(recording)
    }

    /// An address as URL(string:) splits it, none when it does not parse.
    private static func address(_ text: String) -> (URL, J)? {
        guard let url = URL(string: text) else { return nil }
        return (url, obj(["scheme": str(url.scheme), "host": str(url.host)]))
    }

    private static func hosts(_ recording: Recording) {
        let addresses = [
            "https://Mail.Example.COM:8443/inbox?q=1#top", "HTTP://example.com./", "https://user:secret@example.com/",
            "https://example.com../", "http://localhost/", "https://127.0.0.1:80/", "Https://A.B/",
            "https://%45xample.com/", "https://%C3%89cole.fr/", "https://\u{00C9}COLE.fr/", "https://例え.jp/",
            "https://xn--r8jz45g.jp/", "https:///path", "https://", "https://:443/",
            "http://[2001:DB8::1]:8080/", "http://[::1]/", "http://[::]/", "http://[::2]/", "http://[::1:0]/",
            "http://[::ffff]/", "http://[::ffff:0]/", "http://[::ffff:1.2.3.4]/", "http://[::1.2.3.4]/",
            "http://[::0.0.0.1]/", "http://[0:0:0:0:0:0:0:1]/", "http://[1:0:0:2:0:0:0:3]/", "http://[1:0:0:2:0:0:3:4]/",
            "http://[1:0:2:3:4:5:6:7]/", "http://[1:2:3:4:5:6:7:0]/", "http://[0:0:1:0:0:0:0:0]/",
            "http://[64:ff9b::1.2.3.4]/", "http://[::ffff:abcd:1234]/", "http://[FE80::1%25zz9]/", "http://[fe80::1%251]/", "http://[fe80::1%25]/",
            "http://[2001:db8::1%25zz9]/", "http://[::1%25zz9]/", "http://[1.2.3.4%25zz9]/", "http://[v1.fe]/",
            "http://[1::2::3]/", "http://[::FFFF:1.2.3.4]/", "http://[0::ffff:0:1.2.3.4]/",
            "file:///tmp/a", "about:blank", "chrome://settings", "ftp://example.com/", "mailto:a@example.com",
            "ws://example.com/", "example.com", "//example.com/",
        ]
        for text in addresses {
            guard let (url, input) = address(text) else { continue }
            recording.add("manual", "website.host", obj(["address": input]), ok(str(WebsiteHost.host(of: url))),
                          extra: ["case": .string(text)])
        }
    }

    /// Every address the domain could be read from, generously: the core asks only for some of them.
    private static func parsed(_ text: String) -> J {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        var candidates: [String] = []
        for typed in [text, trimmed] {
            for whole in [typed, "https://" + typed] {
                candidates.append(whole)
                if let separator = whole.range(of: "://") {
                    candidates.append(String(whole[..<separator.upperBound]) + "[" + whole[separator.upperBound...] + "]")
                }
            }
        }
        var fields: [String: J] = [:]
        for candidate in candidates {
            if let (_, input) = address(candidate) { fields[candidate] = input }
        }
        return .object(fields)
    }

    private static func domains(_ recording: Recording) {
        let long = String(repeating: "a", count: 63)
        let texts = [
            "example.com", "*.example.com", "www.example.com", "EXAMPLE.COM", "localhost", "localhost.",
            "127.0.0.1", "*.127.0.0.1", "256.1.1.1", "1.2.3", "1.2.3.4.5", "01.2.3.4", "1.2.3.4:80", "example.123", "123",
            "::1", "[::1]", "[::1]:80", "2001:db8::1", "2001:DB8:0:0:0:0:0:1", "fe80::1", "::ffff:1.2.3.4", "1::2::3",
            "http://[2001:DB8::1]:8080/x", "https://Mail.Example.COM/inbox", "user@example.com", "example.com:8080",
            "example.com/path?q", "ftp://example.com", "mailto:a@example.com", "https://", "", "   ", "*.", "*.*.example.com",
            "*example.com", "exa_mple.com", "exa mple.com", "-example.com", "example..com", ".example.com", "example.com.",
            "a.b.c.d.e", "ex%41mple.com", "例え.jp", "xn--r8jz45g.jp", "\u{00E9}.com",
            "  example.com  ", "\texample.com\n", "\u{00A0}example.com", "\u{3000}example.com", "\u{200B}example.com",
            "\u{0085}example.com", "\u{2028}example.com", "example.com\u{FEFF}", "\r\nexample.com\r\n",
            [long, long, long, String(repeating: "a", count: 61)].joined(separator: "."),
            [long, long, long, String(repeating: "a", count: 62)].joined(separator: "."),
        ]
        for text in texts {
            let answer = WebsiteHost.normalized(userInput: text)
                .map { obj(["domain": .string($0.domain), "includesSubdomains": .bool($0.includesSubdomains)]) } ?? .null
            recording.add("manual", "website.domain", obj(["text": .string(text), "parsed": parsed(text)]), ok(answer),
                          extra: ["case": .string(text)])
        }
    }

    private static func titles(_ recording: Recording) {
        let titles = [
            "cedar: keyboard", "maple: a: b", "maple:keyboard", ": x", " maple: x", "ma ple: x", "maple : x",
            "maple:  x", "maple: ", "maple:", "", "keyboard", "a b: c: d", "maple\u{00A0}x: y", "a\u{3000}b: c",
            "a\u{0085}b: c", "a\u{200B}b: c", "a\u{180E}b: c", "a\u{FEFF}b: c", "a\tb: c", "a\nb: c", "a\r\nb: c",
            "maple:\u{0020}\u{0301}x", "maple\u{0301}: x", "日本: x", "\u{1F642}: x", "a:\u{00A0}b", "a\u{FF1A} b",
            "\u{2170}: x", "a\u{2028}b: c",
        ]
        titles.forEach { title(recording, $0) }
    }

    private static func title(_ recording: Recording, _ title: String) {
        recording.add("manual", "herdr.machineInTitle", obj(["title": .string(title)]),
                      ok(str(HerdrSurface.machine(inWindowTitle: title))), extra: ["case": .string(title)])
    }

    /// Titles a shell writes, added after the first recording; they go last so that no earlier case changes its id.
    static func shellTitles(_ recording: Recording) {
        ["user@host: ~/work", "user@host: vim", "me@box.local: ~", "box: editor"].forEach { title(recording, $0) }
    }

    /// café written two ways in a title and in a target or this Mac's name. Added after the second recording, so
    /// these go last and no earlier case changes its id.
    static func twoSpellingMachines(_ recording: Recording) {
        let machines = [HerdrMachine(id: "m9", label: "x", target: "me@caf\u{00E9}.local", isEnabled: true, isSelected: false)]
        let cases: [(String, String, String?)] = [
            ("no label matches, the target's host composed, the title decomposed", "cafe\u{0301}", nil),
            ("this Mac's name composed, the title decomposed", "cafe\u{0301}", "caf\u{00E9}"),
        ]
        for (name, title, local) in cases {
            let input = obj(["name": .string(title), "local": str(local), "machines": .array(machines.map(machineJSON))])
            let answer = HerdrRemote.machine(titleMachine: title, localMachine: local, machines: machines)?.id
            recording.add("manual", "herdr.machine", input, ok(str(answer)), extra: ["case": .string(name)])
        }
    }

    private static func machineJSON(_ machine: HerdrMachine) -> J {
        obj(["id": .string(machine.id), "label": .string(machine.label), "target": .string(machine.target),
             "isEnabled": .bool(machine.isEnabled), "isSelected": .bool(machine.isSelected)])
    }

    private static func machines(_ recording: Recording) {
        func machine(_ id: String, _ label: String, _ target: String, enabled: Bool = true, selected: Bool = false) -> HerdrMachine {
            HerdrMachine(id: id, label: label, target: target, isEnabled: enabled, isSelected: selected)
        }
        let maple = machine("m1", "maple", "maple")
        let mars = machine("m2", "Mars", "user@mars.lan:22")
        let cases: [(String, String, String?, [HerdrMachine])] = [
            ("the title names this Mac", "maple", "maple", [maple]),
            ("a label", "maple", "mac", [maple, mars]),
            ("a label, no local name", "maple", nil, [maple]),
            ("a short host", "mars", "mac", [maple, mars]),
            ("the label is case sensitive", "mars", "mac", [machine("m2", "Mars", "x")]),
            ("user and domain", "maple", nil, [machine("m3", "v", "user@maple.lan")]),
            ("a port", "maple", nil, [machine("m3", "v", "maple:2222")]),
            ("two at signs", "maple", nil, [machine("m3", "v", "a@b@maple.x")]),
            ("a trailing dot", "maple", nil, [machine("m3", "v", "maple.")]),
            ("a leading dot", "", nil, [machine("m3", "v", ".maple")]),
            ("only an at sign", "maple", nil, [machine("m3", "v", "@maple")]),
            ("a trailing at sign", "", nil, [machine("m3", "v", "maple@")]),
            ("an empty target", "", nil, [machine("m3", "v", "")]),
            ("a bracketed address", "[", nil, [machine("m3", "v", "[::1]:22")]),
            ("an address after the user", "user@[fe80", nil, [machine("m3", "v", "user@[fe80::1]")]),
            ("two named", "maple", nil, [maple, machine("m4", "maple", "other")]),
            ("label of one, host of another", "maple", nil, [maple, machine("m4", "x", "maple.lan")]),
            ("a disabled named one, one selected", "maple", nil,
             [machine("m1", "maple", "maple", enabled: false), machine("m5", "e", "e", selected: true)]),
            ("none named, one selected", "pluto", nil, [maple, machine("m5", "e", "e", selected: true)]),
            ("none named, two selected", "pluto", nil,
             [machine("m5", "e", "e", selected: true), machine("m6", "f", "f", selected: true)]),
            ("none named, the selected one disabled", "pluto", nil, [machine("m5", "e", "e", enabled: false, selected: true)]),
            ("none named, none selected", "pluto", nil, [maple, mars]),
            ("no machines", "maple", nil, []),
            ("a composed and a decomposed label", "cafe\u{0301}", nil, [machine("m7", "caf\u{00E9}", "x")]),
            ("a combining mark after the at sign", "\u{0301}maple", nil, [machine("m8", "x", "x@\u{0301}maple")]),
        ]
        for (name, title, local, list) in cases {
            let input = obj(["name": .string(title), "local": str(local), "machines": .array(list.map(machineJSON))])
            let answer = HerdrRemote.machine(titleMachine: title, localMachine: local, machines: list)?.id
            recording.add("manual", "herdr.machine", input, ok(str(answer)), extra: ["case": .string(name)])
        }
    }
}
