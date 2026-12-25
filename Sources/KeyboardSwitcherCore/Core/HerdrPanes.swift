import CmdimeCore
import Foundation

extension HerdrSurface {
    /// The machine a window title drawn by Herdr starts with ("host: tab" names host): the text before
    /// the first ": " when it is one word. Nil for a title of another shape, which is how a plain
    /// terminal tab reads. The rest of the title is not looked at.
    public static func machine(inWindowTitle title: String) -> String? {
        Core.ask("herdr.machineInTitle", ["title": title])
    }

    /// A program name against the rules: exact and case sensitive. A program that could not be
    /// read is `unknown`.
    public static func context(program: String?, rules: [ProgramRule]) -> ProgramContext {
        Core.ask("rules.programContext", ["program": program, "rules": rules], otherwise: .unknown)
    }
}

extension HerdrRemote {
    /// The machine a Herdr window title names, when it is not this Mac. Herdr writes the host name
    /// of the server the panes run on (`{hostname}: ...`), which is not always a machine's label:
    /// the label or the host part of the ssh target is matched first, and when neither does, the one
    /// machine the client has selected (Herdr updates that about a second after the view changes).
    /// Disabled machines are never asked.
    public static func machine(titleMachine: String, localMachine: String?, machines: [HerdrMachine]) -> HerdrMachine? {
        // Two machines can carry one id, so each goes by its place in the list here.
        let placed = machines.enumerated().map { place, machine in
            HerdrMachine(
                id: String(place), label: machine.label, target: machine.target, isEnabled: machine.isEnabled, isSelected: machine.isSelected
            )
        }
        let place = Core.ask("herdr.machine", ["name": titleMachine, "local": localMachine, "machines": placed], as: String?.self)
        return place.flatMap(Int.init).map { machines[$0] }
    }
}
