// ABOUTME: J13's outbound line — what rode with a submitted turn, led by the `↑ OUT` marker
// ABOUTME: (`docs/design/specs/timeline-rail.md`, "Outbound line"). Text only: no link, no control.

export function OutboundLine({ text }: { text: string }) {
  return (
    <p className="outbound-line">
      <span className="outbound-line__marker">↑ OUT</span>
      {text}
    </p>
  );
}
