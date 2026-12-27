import AuthenticationServices
import SwiftUI
@preconcurrency import GoogleSignIn
@preconcurrency import MSAL

@MainActor
protocol GoogleLogin: AnyObject {
    var configuration: GIDConfiguration? { get set }
    func signIn(withPresenting: UIViewController, hint: String?, additionalScopes: [String]?, nonce: String?) async throws -> GIDSignInResult
}

@MainActor
protocol MicrosoftLogin {
    func acquireToken(with: MSALInteractiveTokenParameters) async throws -> MSALResult
}

extension GIDSignIn: GoogleLogin {}
extension MSALPublicClientApplication: MicrosoftLogin {}

enum SignInStep: String {
    case browser, challenge, provider, exchange, keychain

    // SDK messages and callback URLs can contain account details or tokens.
    func failure(_ error: Error) -> String {
        if case AccountError.status(let status) = error {
            return "\(rawValue): HTTP \(status)"
        }

        let cause = error as NSError
        guard cause.domain == MSALErrorDomain else { return "\(rawValue): error \(cause.code)" }
        let code = "\(rawValue): MSAL \(cause.code)"
        guard let detail = cause.userInfo[MSALInternalErrorCodeKey] as? Int else { return code }
        return "\(code) (internal \(detail))"
    }
}

@MainActor
struct SignInClients {
    var google: GoogleLogin = GIDSignIn.sharedInstance
    var microsoft: (MSALPublicClientApplicationConfig) throws -> MicrosoftLogin = MSALPublicClientApplication.init(configuration:)
}

struct ProviderOptions: Decodable {
    let providers: [String]
    let ios: [AppClient]?

    static let labels = ["apple": "Apple", "google": "Google", "microsoft": "Microsoft"]
}

struct AppClient: Decodable {
    let provider: String
    let client: String
    let server: String
    let issuer: String

    @MainActor
    static let handle: @MainActor (URL) -> Void = { url in
        if url.scheme == "msauth.com.getyoudo.ios" {
            MSALPublicClientApplication.handleMSALResponse(url, sourceApplication: nil)
            return
        }
        GIDSignIn.sharedInstance.handle(url)
    }

    var installed: Bool {
        if provider != "google" { return true }
        // The Google SDK raises an exception if its return scheme isn't registered.
        let types = Bundle.main.infoDictionary?["CFBundleURLTypes"] as? [[String: Any]]
        let schemes = types?.first?["CFBundleURLSchemes"] as? [String]
        return schemes?.contains(client.split(separator: ".").reversed().joined(separator: ".")) == true
    }

    typealias AppleRequest = @MainActor (ASAuthorizationRequest) async throws -> ASAuthorizationResult

    // The SDKs own presentation. Only a short-lived proof goes to YouDo.
    @MainActor
    func authenticate(_ nonce: String, apple: AppleRequest,
                      clients: SignInClients = SignInClients()) async throws -> String {
        if provider == "apple" {
            let request = ASAuthorizationAppleIDProvider().createRequest()
            request.requestedScopes = [.email]
            request.nonce = nonce
            guard case let .appleID(result) = try await apple(request) else { throw AccountError.authenticationFailed }
            return try Self.proof(result.authorizationCode)
        }

        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        guard let presenter = scenes.compactMap(\.keyWindow).first?.rootViewController else { throw AccountError.authenticationFailed }
        if provider == "google" {
            let google = clients.google
            google.configuration = GIDConfiguration(clientID: client, serverClientID: server)
            return try await Self.token(google.signIn(withPresenting: presenter, hint: nil, additionalScopes: nil, nonce: nonce).user.idToken?.tokenString)
        }

        guard let url = URL(string: issuer) else { throw AccountError.invalidResponse }
        let authority = try MSALAADAuthority(url: url.deletingLastPathComponent())
        let config = MSALPublicClientApplicationConfig(clientId: client, redirectUri: "msauth.com.getyoudo.ios://auth", authority: authority)
        let app = try clients.microsoft(config)
        let web = MSALWebviewParameters(authPresentationViewController: presenter)
        // Ask for delegated access to YouDo and let MSAL choose Authenticator or the browser.
        let scope = "api://" + server + "/YouDo.SignIn"
        let parameters = MSALInteractiveTokenParameters(scopes: [scope], webviewParameters: web)
        return try await Self.token(app.acquireToken(with: parameters).accessToken)
    }

    static func proof(_ data: Data?) throws -> String {
        guard let data, let code = String(data: data, encoding: .utf8) else { throw AccountError.authenticationFailed }
        return try token(code)
    }

    static func token(_ value: String?) throws -> String {
        guard let value, !value.isEmpty else { throw AccountError.authenticationFailed }
        return value
    }

}

struct ProviderButton: View {
    static let height: CGFloat = 44
    static let radius: CGFloat = 8
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.displayScale) private var displayScale
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Image(label).resizable().scaledToFit()
                    .frame(width: 14, height: 14)
                    .accessibilityHidden(true)

                // Match the native Apple button at its fixed 44-point height.
                Text("Sign in with " + label)
                    .font(.system(size: 17, weight: .medium))
                    .lineLimit(1)
            }
            .foregroundStyle(.black)
            .frame(maxWidth: .infinity)
            .frame(height: Self.height)
            .background(.white, in: RoundedRectangle(cornerRadius: Self.radius))
            .overlay {
                if colorScheme == .light {
                    RoundedRectangle(cornerRadius: Self.radius).strokeBorder(.black, lineWidth: 2 / displayScale)
                }
            }
        }
        .buttonStyle(.plain)
    }
}

struct AppleSignInButton: UIViewRepresentable {
    let style: ASAuthorizationAppleIDButton.Style
    let action: () -> Void

    func makeUIView(context: Context) -> ASAuthorizationAppleIDButton {
        let button = ASAuthorizationAppleIDButton(type: .signIn, style: style)
        button.cornerRadius = ProviderButton.radius
        button.addAction(UIAction { _ in action() }, for: .touchUpInside)
        return button
    }

    func updateUIView(_ button: ASAuthorizationAppleIDButton, context: Context) {}
}
