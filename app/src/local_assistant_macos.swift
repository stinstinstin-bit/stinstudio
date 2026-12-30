import Foundation
#if canImport(FoundationModels)
import FoundationModels
#endif
struct Request: Decodable { let instructions: String; let prompt: String }
struct Reply: Codable { let answer: String; let actions: [String] }
@main struct StudioLocalAssistant {
    static func main() async {
        do {
            let data = FileHandle.standardInput.readDataToEndOfFile()
            let request = try JSONDecoder().decode(Request.self, from: data)
            #if canImport(FoundationModels)
            if #available(macOS 26.0, *), SystemLanguageModel.default.isAvailable {
                let schema = try GenerationSchema(root: DynamicGenerationSchema(name: "StudioReply", properties: [
                    .init(name: "answer", description: "Truthful concise explanation. Never claim any action already happened.", schema: .init(type: String.self)),
                    .init(name: "actions", description: "Exact tool strings using only grammar provided. Empty if no action.", schema: .init(arrayOf: .init(type: String.self), maximumElements: 20))
                ]), dependencies: [])
                let session = LanguageModelSession(instructions: request.instructions)
                let response = try await session.respond(to: request.prompt, schema: schema)
                let reply = Reply(answer: try response.content.value(String.self, forProperty: "answer"), actions: try response.content.value([String].self, forProperty: "actions"))
                FileHandle.standardOutput.write(try JSONEncoder().encode(reply))
                return
            }
            #endif
            FileHandle.standardError.write(Data("On-device language model unavailable".utf8)); exit(2)
        } catch { FileHandle.standardError.write(Data(String(describing: error).utf8)); exit(1) }
    }
}
