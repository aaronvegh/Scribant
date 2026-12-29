import Foundation

extension Core.Failure {
    /// What to tell the person: a sentence of the app's, with the core's detail inside it
    /// where that helps.
    var said: String {
        switch kind {
        case .unreachable:
            String(localized: "The server could not be reached. \(message)")
        case .untrusted:
            String(localized: "The server’s certificate is not trusted. If your organisation runs its own certificate authority, add its certificate.")
        case .orgKeyMismatch:
            String(localized: "This server does not hold the organisation key you confirmed. Do not continue; tell your admin.")
        case .refused:
            String(localized: "The server refused: \(message)")
        case .notAllowed:
            String(localized: "That can’t be done: \(message)")
        case .noAccount:
            ThisDevice.says(mac: String(localized: "That account is no longer on this Mac."), pad: String(localized: "That account is no longer on this iPad."), phone: String(localized: "That account is no longer on this iPhone."))
        case .failed:
            ThisDevice.says(mac: String(localized: "Something went wrong on this Mac: \(message)"), pad: String(localized: "Something went wrong on this iPad: \(message)"), phone: String(localized: "Something went wrong on this iPhone: \(message)"))
        }
    }
}

extension Error {
    /// What to tell the person about any failure.
    var said: String {
        (self as? Core.Failure)?.said ?? localizedDescription
    }
}
