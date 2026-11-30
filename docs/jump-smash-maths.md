# The maths behind the badminton jump smash

The jump smash uses **kinematics**. The animation sets the timing of the feet, hips, shoulders, elbow, and racket. Geometry determines where the racket meets the shuttle.

## 1. The bounds and jump

Each foot has its own takeoff time, landing time, and destination. For one bound, let $u$ run from 0 at takeoff to 1 at landing. Let $D$ be the backward distance of the bound and $H$ be the maximum foot lift.

$$
\begin{aligned}
\text{Backward travel} &= D(3u^2-2u^3) \\
\text{Foot lift} &= H\sin^2(\pi u)
\end{aligned}
$$

Halfway through the bound, the foot has covered half the distance and reached its highest point. Both curves have zero slope at their endpoints, so the shoe eases off the floor and settles on landing. The feet use different timings. At overhead contact, the **right foot is 0.64 m farther back** than the left.

The main jump uses a separate curve for the pelvis. It dips **0.27 m below** the ready pose during the crouch and reaches **0.99 m above** it at contact. These heights are animation settings.

For a real airborne player, the centre of mass approximately follows

$$
y(t)=y_0+v_0t-\tfrac12gt^2
$$

Here $t$ is time since takeoff, $y_0$ is the initial height, $v_0$ is the upward speed at takeoff, and $g\approx9.81\ \mathrm{m/s^2}$. Bending the knees can lift the feet higher even as the centre of mass starts descending.

## 2. The body turn and racket speed

The hips, chest, arm, and racket each have their own angle over time. At contact, the hips are turned **31°** from facing the net, while the chest is still turned **77°** toward the sideline. That **46° difference** is the visible twist in the torso.

Over the final 0.10 seconds before contact, the shaft sweeps from **112° behind upright to 32° in front**. That is 144°, or about 2.51 radians. The centre of the strings sits 0.553 m from the hand. Using $v=r\omega$, the speed contribution from that angular sweep alone averages roughly

$$
v_{\mathrm{sweep}}=r\,\frac{\Delta\theta}{\Delta t}
\approx 0.553\,\frac{2.51}{0.10}
\approx 13.9\ \mathrm{m/s}
$$

The hand also moves as the shoulder turns and the elbow extends. Its velocity adds to the racket's rotational velocity as a **vector**, so both the speed and direction of the hand matter at contact.

## 3. Contact and shuttle flight

Contact happens at **1.42 seconds**, frame 71 of the reference animation. The app calculates the string-bed centre from the hand position and racket orientation, then places the cork centre **14 mm in front of the strings**, one cork radius away. From there, a separate curve sends the shuttle downward across the net.

The swing and shuttle share a contact point and time. The outgoing trajectory is set independently, so changing the swing speed alone leaves the shuttle's exit speed unchanged. A physics-driven version would calculate the outgoing velocity from the moving racket face and then apply gravity and air drag.

[Motion equations and keyframes](../ray-tracing-demo/src/ray_scene/motion.rs) · [Watch the animated smash](../ray-tracing-demo/dist/baseline-smash.gif)
