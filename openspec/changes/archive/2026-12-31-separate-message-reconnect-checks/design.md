# Design

Give read-only checks of prior Message attempts their own scheduling slot
per window. Keep fresh Message inputs on the existing ordered input path.
The check can resolve or expire the original attempt, while input
permission and matching Receipts remain bound to their original attempts.
A slow check therefore leaves fresh input free to proceed without
granting another input for the older Message.
