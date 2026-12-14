import AVFoundation
import Speech

@main
struct Dictate {
    static func main() async throws {
        guard #available(macOS 26.0, *) else { throw DictationError.unavailable }
        let args = CommandLine.arguments
        guard args.count >= 2 else { throw DictationError.missingAudio }
        let language = args.count > 2 ? args[2] : ""
        let locale = language.isEmpty ? Locale.current : Locale(identifier: language)
        guard let supported = await SpeechTranscriber.supportedLocale(equivalentTo: locale) else {
            throw DictationError.unavailable
        }
        let transcriber = SpeechTranscriber(locale: supported, preset: .transcription)
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
            try await request.downloadAndInstall()
        }
        guard args[1] != "--prepare" else { return }
        let audio = try AVAudioFile(forReading: URL(fileURLWithPath: args[1]))
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        async let text = finalizedText(transcriber)
        do {
            try await analyzer.start(inputAudioFile: audio, finishAfterFile: true)
            print(try await text)
        } catch {
            await analyzer.cancelAndFinishNow()
            throw error
        }
    }

    @available(macOS 26.0, *)
    private static func finalizedText(_ transcriber: SpeechTranscriber) async throws -> String {
        var text = ""
        for try await result in transcriber.results where result.isFinal {
            text += String(result.text.characters)
        }
        return text
    }

    private enum DictationError: Error {
        case unavailable
        case missingAudio
    }
}
