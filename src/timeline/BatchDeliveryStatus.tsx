// ABOUTME: An interrupted `Address all` run's delivered / not delivered account (ux-design.md §2 exit
// ABOUTME: table): the two counts, and each comment that had nothing delivered for it.
import type { BatchDelivery } from "./types";

function comments(count: number): string {
  return `${count} ${count === 1 ? "comment" : "comments"}`;
}

export function BatchDeliveryStatus({ delivered, undelivered }: BatchDelivery) {
  return (
    <div className="batch-delivery-status" role="status">
      <p className="batch-delivery-status__counts">
        Delivered: {comments(delivered)} · Not delivered: {comments(undelivered.length)}
      </p>
      {undelivered.length > 0 && (
        <ul className="batch-delivery-status__list" aria-label="Comments with nothing delivered">
          {undelivered.map(({ commentId, label }) => <li key={commentId}>{label}</li>)}
        </ul>
      )}
    </div>
  );
}
