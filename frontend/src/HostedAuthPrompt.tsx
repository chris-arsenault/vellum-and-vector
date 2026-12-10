import { Brand } from "./Brand";
import { ErrorMessage } from "./ErrorMessage";
import type { HostedAuthState } from "./useHostedAuth";

export function HostedAuthPrompt({ auth }: { auth: HostedAuthState }) {
  return (
    <main className="welcome">
      <div className="welcome-card">
        <Brand />
        <h1>Your atlas</h1>
        <p>
          Sign in with your Ahara account to generate, edit, and reopen maps stored on AWS, or keep
          working with maps saved in this browser.
        </p>
        <button className="primary" type="button" onClick={auth.signIn}>
          Sign in with Ahara
        </button>
        <button type="button" onClick={() => auth.toggleLocalMode(true)}>
          Use browser-local mode
        </button>
        <ErrorMessage error={auth.error} />
      </div>
    </main>
  );
}
