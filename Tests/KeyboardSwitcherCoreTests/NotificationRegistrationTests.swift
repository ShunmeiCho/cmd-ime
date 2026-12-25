import Testing
@testable import KeyboardSwitcherCore

struct NotificationRegistrationTests {
    @Test("what failed the first time is tried again, and only that")
    func secondAttempt() {
        var registration = NotificationRegistration(["focus", "window", "title"])
        var tried: [String] = []

        let pause = registration.attempt { name in
            tried.append(name)
            return name == "window" ? .failed : .registered
        }
        #expect(pause != nil)
        #expect(registration.missing == ["window"])

        let next = registration.attempt { name in
            tried.append(name)
            return .registered
        }
        #expect(next == nil)
        #expect(registration.missing.isEmpty)
        #expect(tried == ["focus", "window", "title", "window"])
    }

    @Test("an app that always refuses is left alone after a while, with longer and longer pauses")
    func givesUp() {
        var registration = NotificationRegistration(["focus"])
        var attempts = 0
        var pauses: [Double] = []
        while attempts < 100 {
            attempts += 1
            guard let pause = registration.attempt({ _ in .failed }) else { break }
            pauses.append(pause)
        }

        #expect(attempts == 6)
        #expect(pauses == pauses.sorted())
        #expect(pauses.allSatisfy { $0 > 0 })
    }

    @Test("a notification the app does not have is not asked for again")
    func unsupported() {
        var registration = NotificationRegistration(["focus", "title"])

        let pause = registration.attempt { $0 == "title" ? .unsupported : .registered }

        #expect(pause == nil)
    }
}
